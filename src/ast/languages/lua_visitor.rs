/// Tree-sitter-based Lua AST visitor
#[cfg(feature = "lua-ast")]
struct LuaTreeSitterVisitor<'a> {
    dag: &'a mut AstDag,
    content: &'a str,
    current_parent: Option<u32>,
}

#[cfg(feature = "lua-ast")]
impl<'a> LuaTreeSitterVisitor<'a> {
    fn new(dag: &'a mut AstDag, content: &'a str) -> Self {
        Self {
            dag,
            content,
            current_parent: None,
        }
    }

    fn add_node(&mut self, kind: AstKind) -> u32 {
        let mut node = UnifiedAstNode::new(kind, Language::Lua);

        if let Some(parent) = self.current_parent {
            node.parent = parent;
        }

        self.dag.add_node(node)
    }

    /// Check if a function_call node is a `require(...)` call
    fn is_require_call(&self, node: &tree_sitter::Node) -> bool {
        // In tree-sitter-lua 0.2.0, function_call has a child "name" or the
        // first named child is an identifier
        for child in node.children(&mut node.walk()) {
            if child.kind() == "identifier" {
                let text = child.utf8_text(self.content.as_bytes()).unwrap_or_default();
                if text == "require" {
                    return true;
                }
            }
            // Also check dot_index_expression for nested calls like foo.require
            // but the simple case is just `require("module")`
        }
        false
    }

    fn visit_node(&mut self, node: &tree_sitter::Node, parent: Option<u32>) {
        let old_parent = self.current_parent;
        self.current_parent = parent;
        let mut parent_of_children = parent;

        match node.kind() {
            "function_definition" | "function_declaration" => {
                let key = self.add_node(AstKind::Function(FunctionKind::Regular));
                self.current_parent = Some(key);
                parent_of_children = Some(key);
            }
            "variable_declaration" => {
                self.add_node(AstKind::Variable(VarKind::Let));
            }
            "do_statement" => {
                self.add_node(AstKind::Statement(StmtKind::Block));
            }
            "return_statement" => {
                self.add_node(AstKind::Statement(StmtKind::Return));
            }
            "table_constructor" => {
                self.add_node(AstKind::Class(ClassKind::Regular));
            }
            "if_statement" | "elseif_statement" => self.add_branch(StmtKind::If),
            "for_statement" => self.add_branch(StmtKind::For),
            "while_statement" => self.add_branch(StmtKind::While),
            "repeat_statement" => self.add_branch(StmtKind::DoWhile),
            "function_call" if self.is_require_call(node) => {
                self.add_flagged(AstKind::Import(ImportKind::Module), NodeFlags::IMPORT);
            }
            _ => {}
        }

        let is_operation = node.kind() == "binary_expression";
        for child in node.children(&mut node.walk()) {
            // `and` and `or` add to the cyclomatic complexity.
            if is_operation && matches!(child.kind(), "and" | "or") {
                self.add_branch(StmtKind::Block);
            }
            self.visit_node(&child, parent_of_children);
        }

        self.current_parent = old_parent;
    }

    /// A statement that splits the control flow.
    fn add_branch(&mut self, kind: StmtKind) {
        self.add_flagged(AstKind::Statement(kind), NodeFlags::CONTROL_FLOW);
    }

    /// A node with one flag and no parent.
    fn add_flagged(&mut self, kind: AstKind, flag: u8) {
        let mut node = UnifiedAstNode::new(kind, Language::Lua);
        node.flags.set(flag);
        self.dag.add_node(node);
    }
}
