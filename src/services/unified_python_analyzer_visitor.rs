#[cfg(feature = "python-ast")]
fn build_qualified_name(class_stack: &[String], name: &str) -> String {
    if class_stack.is_empty() {
        name.to_string()
    } else {
        format!("{}::{}", class_stack.join("::"), name)
    }
}

/// By convention, a name with one underscore in front is private; `__init__` and the like are not.
#[cfg(feature = "python-ast")]
fn visibility(name: &str) -> &'static str {
    match name.starts_with('_') && !name.ends_with("__") {
        true => "private",
        false => "public",
    }
}

#[cfg(feature = "python-ast")]
fn visit_function_def(
    node: &tree_sitter::Node,
    source: &str,
    items: &mut Vec<AstItem>,
    class_stack: &[String],
) {
    if let Some(name_node) = node.child_by_field_name("name") {
        let name = &source[name_node.byte_range()];
        items.push(AstItem::Function {
            name: build_qualified_name(class_stack, name),
            visibility: visibility(name).to_string(),
            is_async: node.child(0).is_some_and(|first| first.kind() == "async"),
            line: node.start_position().row + 1,
        });
    }
}

#[cfg(feature = "python-ast")]
fn visit_class_def(
    node: &tree_sitter::Node,
    source: &str,
    items: &mut Vec<AstItem>,
    class_stack: &mut Vec<String>,
) -> bool {
    let name_node = match node.child_by_field_name("name") {
        Some(n) => n,
        None => return false,
    };
    let name = &source[name_node.byte_range()];
    items.push(AstItem::Struct {
        name: build_qualified_name(class_stack, name),
        visibility: "public".to_string(),
        fields_count: 0,
        derives: Vec::new(),
        line: node.start_position().row + 1,
    });
    class_stack.push(name.to_string());
    true
}

/// The imports of one `import a, b.c as d` or `from a import b, c` statement.
#[cfg(feature = "python-ast")]
fn python_imports(node: &tree_sitter::Node, source: &str) -> Vec<AstItem> {
    let text = |node: tree_sitter::Node| source[node.byte_range()].to_string();
    let line = node.start_position().row + 1;
    let mut cursor = node.walk();
    let names = node.children_by_field_name("name", &mut cursor).map(|name| {
        let original = name.child_by_field_name("name").unwrap_or(name);
        (text(original), name.child_by_field_name("alias").map(text))
    });
    let Some(module) = node.child_by_field_name("module_name") else {
        let import = |(module, alias)| AstItem::Import {
            module,
            items: vec![],
            alias,
            line,
        };
        return names.map(import).collect();
    };
    vec![AstItem::Import {
        module: text(module),
        items: names.map(|(name, _)| name).collect(),
        alias: None,
        line,
    }]
}

impl UnifiedPythonAnalyzer {
    #[cfg(feature = "python-ast")]
    /// The imports of the file, then its classes and functions, for the dependency graph.
    pub(crate) async fn items_and_imports(&self) -> Result<Vec<AstItem>, AnalysisError> {
        let content = tokio::fs::read_to_string(&self.file_path).await?;
        let tree = self.parse_python(&content)?;
        let mut items = Vec::new();
        let mut open = vec![tree.root_node()];
        while let Some(node) = open.pop() {
            if matches!(node.kind(), "import_statement" | "import_from_statement") {
                items.extend(python_imports(&node, &content));
            }
            open.extend((0..node.child_count()).rev().filter_map(|i| node.child(i as _)));
        }
        items.extend(self.extract_ast_items(&tree, &content));
        Ok(items)
    }

    #[cfg(feature = "python-ast")]
    fn extract_ast_items(&self, tree: &Tree, source: &str) -> Vec<AstItem> {
        let mut items = Vec::new();
        let root = tree.root_node();
        self.visit_node_for_items(&root, source, &mut items, &mut Vec::new());
        items
    }

    #[cfg(feature = "python-ast")]
    fn visit_node_for_items(
        &self,
        node: &tree_sitter::Node,
        source: &str,
        items: &mut Vec<AstItem>,
        class_stack: &mut Vec<String>,
    ) {
        match node.kind() {
            "function_definition" => {
                visit_function_def(node, source, items, class_stack);
                for child in node.children(&mut node.walk()) {
                    self.visit_node_for_items(&child, source, items, class_stack);
                }
            }
            "class_definition" => {
                let pushed = visit_class_def(node, source, items, class_stack);
                for child in node.children(&mut node.walk()) {
                    self.visit_node_for_items(&child, source, items, class_stack);
                }
                if pushed {
                    class_stack.pop();
                }
            }
            _ => {
                for child in node.children(&mut node.walk()) {
                    self.visit_node_for_items(&child, source, items, class_stack);
                }
            }
        }
    }
}
