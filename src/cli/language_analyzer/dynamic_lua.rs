// LuaAnalyzer implementation methods (included from dynamic.rs)

fn starts_with_any(line: &str, starts: &[&str]) -> bool {
    starts.iter().any(|start| line.starts_with(start))
}

fn opens_block(line: &str) -> bool {
    const STARTS: [&str; 7] = [
        "function ",
        "local function ",
        "if ",
        "for ",
        "while ",
        "do ",
        "repeat",
    ];
    line == "do" || starts_with_any(line, &STARTS)
}

fn closes_block(line: &str) -> bool {
    line == "end" || starts_with_any(line, &["end)", "end,", "end ", "until "])
}

impl LuaAnalyzer {
    // ===== Tree-sitter implementation =====

    #[cfg(feature = "lua-ast")]
    fn extract_functions_treesitter(&self, content: &str) -> Option<Vec<FunctionInfo>> {
        use tree_sitter::Parser as TsParser;
        let mut parser = TsParser::new();
        parser
            .set_language(&tree_sitter_lua::LANGUAGE.into())
            .ok()?;
        let tree = parser.parse(content, None)?;
        let mut functions = Vec::new();
        Self::collect_functions(&tree.root_node(), content, &mut functions);
        Some(functions)
    }

    #[cfg(feature = "lua-ast")]
    fn collect_functions(node: &tree_sitter::Node, source: &str, out: &mut Vec<FunctionInfo>) {
        match node.kind() {
            "function_declaration" | "function_definition" => {
                let name = Self::ts_function_name(node, source);
                out.push(FunctionInfo {
                    name,
                    line_start: node.start_position().row,
                    line_end: node.end_position().row,
                });
            }
            _ => {}
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            Self::collect_functions(&child, source, out);
        }
    }

    #[cfg(feature = "lua-ast")]
    fn ts_function_name(node: &tree_sitter::Node, source: &str) -> String {
        if let Some(name_node) = node.child_by_field_name("name") {
            return source[name_node.byte_range()].to_string();
        }
        // Anonymous function -- try parent assignment: local foo = function(...)
        if let Some(parent) = node.parent() {
            if parent.kind() == "assignment_statement" || parent.kind() == "variable_declaration" {
                if let Some(var_node) = parent.child_by_field_name("name") {
                    return source[var_node.byte_range()].to_string();
                }
            }
        }
        format!("<anonymous>:{}", node.start_position().row + 1)
    }

    // ===== Heuristic fallback =====

    fn extract_functions_heuristic(&self, content: &str) -> Vec<FunctionInfo> {
        let mut functions = Vec::new();
        let lines: Vec<&str> = content.lines().collect();

        for (line_num, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            if self.is_function_declaration(trimmed) {
                if let Some(name) = self.extract_function_name(trimmed) {
                    let line_end = self.find_function_end(&lines, line_num);
                    functions.push(FunctionInfo {
                        name,
                        line_start: line_num,
                        line_end,
                    });
                }
            }
        }
        functions
    }

    fn estimate_complexity_heuristic(
        &self,
        content: &str,
        function: &FunctionInfo,
    ) -> ComplexityMetrics {
        let lines: Vec<&str> = content.lines().collect();
        let end = function.line_end.min(lines.len() - 1);
        let function_lines = &lines[function.line_start..=end];

        let mut cyclomatic: u16 = 1;
        let mut cognitive: u16 = 0;
        let mut nesting: u8 = 0;
        let mut max_nesting: u8 = 0;

        for line in function_lines {
            let trimmed = line.trim();
            if starts_with_any(trimmed, &["if ", "elseif ", "while ", "for ", "repeat"]) {
                cyclomatic += 1;
                // The first block is the function itself.
                cognitive += u16::from(nesting).max(1);
            }
            if trimmed.contains(" and ") || trimmed.contains(" or ") {
                cyclomatic += 1;
                cognitive += 1;
            }
            if opens_block(trimmed) {
                nesting += 1;
                max_nesting = max_nesting.max(nesting);
            }
            if closes_block(trimmed) {
                nesting = nesting.saturating_sub(1);
            }
        }

        ComplexityMetrics {
            cyclomatic: cyclomatic.min(255),
            cognitive: cognitive.min(255),
            nesting_max: max_nesting.saturating_sub(1),
            lines: function_lines.len() as u16,
            halstead: None,
        }
    }

    fn is_function_declaration(&self, line: &str) -> bool {
        (line.starts_with("function ") || line.starts_with("local function ")) && line.contains('(')
    }

    fn extract_function_name(&self, line: &str) -> Option<String> {
        let after = if let Some(rest) = line.strip_prefix("local function ") {
            rest
        } else {
            line.strip_prefix("function ")?
        };
        let paren_pos = after.find('(')?;
        let name = after.get(..paren_pos).unwrap_or_default().trim();
        if name.is_empty() {
            return None;
        }
        Some(name.to_string())
    }

    fn find_function_end(&self, lines: &[&str], start: usize) -> usize {
        let mut depth: i32 = 0;
        let mut found_first = false;

        for (i, line) in lines.iter().enumerate().skip(start) {
            let trimmed = line.trim();
            if trimmed.starts_with("--") {
                continue;
            }
            if opens_block(trimmed) {
                depth += 1;
                found_first = true;
            }
            if closes_block(trimmed) {
                depth -= 1;
                if found_first && depth <= 0 {
                    return i;
                }
            }
        }
        lines.len() - 1
    }
}
