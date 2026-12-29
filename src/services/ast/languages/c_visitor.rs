// CAstVisitor implementation: constructor, source analysis, and all extraction methods.
// This file is included into c.rs and shares its module scope (no `use` imports here).

#[cfg(feature = "c-ast")]
impl CAstVisitor {
    /// Creates a new C AST visitor
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn new(file_path: &Path) -> Self {
        // Check if file is a header file

        Self {
            items: Vec::new(),
            _file_path: file_path.to_path_buf(),
        }
    }

    /// Analyzes C source code and extracts AST items (complexity ≤10)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn analyze_c_source(mut self, source: &str) -> Result<Vec<AstItem>, String> {
        if source.trim().is_empty() {
            return Ok(vec![]);
        }

        self.extract_function_declarations(source)?;
        self.extract_struct_declarations(source)?;
        self.extract_enum_declarations(source)?;
        self.extract_typedef_declarations(source)?;
        self.extract_global_variables(source)?;

        Ok(self.items)
    }

    /// Extracts function declarations (complexity ≤10)
    fn extract_function_declarations(&mut self, source: &str) -> Result<(), String> {
        let mut in_function = false;
        let mut brace_depth = 0;
        for (line, text) in code_lines(source) {
            let text = text.as_str();
            // Only a function that has a body, not just a declaration
            if !in_function && text.contains('{') && self.is_function_declaration(text) {
                if let Ok(name) = self.extract_function_name(text) {
                    self.items.push(AstItem::Function {
                        name,
                        visibility: visibility(text),
                        is_async: false,
                        line,
                    });
                    in_function = true;
                }
            }
            brace_depth += brace_balance(text);
            in_function &= brace_depth != 0;
        }
        Ok(())
    }

    /// Extracts struct declarations (complexity ≤10)
    fn extract_struct_declarations(&mut self, source: &str) -> Result<(), String> {
        // A function that returns a struct has its parentheses before the brace.
        let starts_struct = |line: &str| {
            let before_brace = line.split_once('{').map(|(before, _)| before);
            line.starts_with("struct ") && before_brace.is_some_and(|before| !before.contains('('))
        };
        let mut brace_depth = 0;
        // Name, first line and number of fields of the struct that is being read
        let mut open: Option<(String, usize, usize)> = None;
        for (line_num, line) in source.lines().map(str::trim).enumerate() {
            if open.is_none() && starts_struct(line) {
                open = word_after(line, "struct").map(|name| (name, line_num + 1, 0));
            }
            if let Some((_, _, fields)) = &mut open {
                *fields += usize::from(!line.is_empty() && !line.starts_with(['{', '}']));
            }
            brace_depth += brace_balance(line);
            let is_end = line.contains('}') && (brace_depth == 0 || line.ends_with(';'));
            if let Some((name, line, fields_count)) = open.take_if(|_| is_end) {
                self.items.push(AstItem::Struct {
                    name,
                    visibility: "public".to_string(),
                    fields_count,
                    derives: vec![],
                    line,
                });
            }
        }
        Ok(())
    }

    /// Extracts enum declarations (complexity ≤10)
    fn extract_enum_declarations(&mut self, source: &str) -> Result<(), String> {
        for (line_num, line) in source.lines().enumerate() {
            let trimmed = line.trim();

            if trimmed.starts_with("enum ") && trimmed.contains("{") {
                if let Some(name) = word_after(trimmed, "enum") {
                    self.items.push(AstItem::Enum {
                        name,
                        visibility: "public".to_string(),
                        variants_count: 1, // Simplified count
                        line: line_num + 1,
                    });
                }
            }
        }
        Ok(())
    }

    /// Extracts typedef declarations (complexity ≤10)
    fn extract_typedef_declarations(&mut self, source: &str) -> Result<(), String> {
        for (line_num, line) in source.lines().enumerate() {
            let trimmed = line.trim();

            if trimmed.starts_with("typedef ") {
                if let Some(name) = typedef_name(trimmed) {
                    self.items.push(AstItem::Struct {
                        name,
                        visibility: "public".to_string(),
                        fields_count: 0,
                        derives: Vec::new(),
                        line: line_num + 1,
                    });
                }
            }
        }
        Ok(())
    }

    /// Extracts global variables (complexity ≤10)
    #[allow(clippy::cast_possible_truncation)]
    fn extract_global_variables(&mut self, source: &str) -> Result<(), String> {
        let mut in_function = false;
        let mut brace_depth = 0;
        for (line, text) in code_lines(source) {
            let text = text.as_str();
            in_function |= self.is_function_declaration(text);
            brace_depth += brace_balance(text);
            in_function &= brace_depth != 0;
            let is_global = !in_function && brace_depth == 0;
            if !is_global || !text.contains(';') || text.contains('(') {
                continue;
            }
            if let Some(name) = self.extract_variable_name(text) {
                // Variables not supported in AstItem, use Struct as placeholder
                self.items.push(AstItem::Struct {
                    name,
                    visibility: visibility(text),
                    fields_count: 0,
                    derives: Vec::new(),
                    line,
                });
            }
        }
        Ok(())
    }

    /// Checks if a line is a function declaration (complexity ≤10)
    fn is_function_declaration(&self, line: &str) -> bool {
        // Basic check: contains parentheses and is not a preprocessing directive
        if !line.contains("(") || line.starts_with("#") {
            return false;
        }

        // Check for common function return types
        let common_types = ["void", "int", "char", "float", "double", "size_t", "bool"];

        for typ in &common_types {
            // Check for pattern like "int foo(" or "static void bar("
            let pattern = format!("{} ", typ);
            if line.contains(&pattern) && line.contains("(") {
                return true;
            }
        }

        // Also check for function pointers
        line.contains("(")
            && line.contains(")")
            && line.contains("*")
            && !line.starts_with("if")
            && !line.starts_with("while")
    }

    /// Extracts function name from declaration line (complexity ≤10)
    fn extract_function_name(&self, line: &str) -> Result<String, String> {
        // Simplified extraction - get text between return type and opening parenthesis
        let after_type = line
            .split_whitespace()
            .skip(1)
            .collect::<Vec<&str>>()
            .join(" ");
        let before_paren = after_type.split('(').next().unwrap_or("");

        // Get last word which should be the function name
        let name = before_paren.split_whitespace().last().unwrap_or("");

        if name.is_empty() {
            Err("Could not extract function name".to_string())
        } else {
            Ok(name.to_string())
        }
    }

    /// Extracts variable name from declaration line (complexity ≤10)
    fn extract_variable_name(&self, line: &str) -> Option<String> {
        // Remove type qualifiers
        let clean_line = line
            .trim()
            .replace("const ", "")
            .replace("static ", "")
            .replace("extern ", "")
            .replace("volatile ", "");

        // Split by whitespace to get the type and name
        let parts: Vec<&str> = clean_line.split_whitespace().collect();

        if parts.len() >= 2 {
            // Second word is usually the variable name (after the type)
            let name_part = parts[1];
            // Handle cases where name might include initialization or array dimensions
            let name = name_part
                .split('=')
                .next()
                .unwrap_or(name_part)
                .split('[')
                .next()
                .unwrap_or(name_part)
                .split('(') // Handle function pointer case
                .next()
                .unwrap_or(name_part)
                .split(';')
                .next()
                .unwrap_or(name_part);

            if !name.is_empty() {
                return Some(name.to_string());
            }
        }
        None
    }
}
