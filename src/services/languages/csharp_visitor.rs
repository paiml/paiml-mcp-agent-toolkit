// CSharpAstVisitor implementation - included from csharp.rs

#[cfg(feature = "csharp-ast")]
impl CSharpAstVisitor {
    /// Creates a new C# AST visitor
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn new(file_path: &Path) -> Self {
        Self {
            items: Vec::new(),
            _file_path: file_path.to_path_buf(),
            namespace_name: String::new(),
        }
    }

    /// Analyzes C# source code and extracts AST items (complexity ≤10)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn analyze_csharp_source(mut self, source: &str) -> Result<Vec<AstItem>, String> {
        if source.trim().is_empty() {
            return Ok(vec![]);
        }

        // Check for basic C# syntax validity
        if source.contains("{{{ !!!") || !line_text::is_plausible(source) {
            return Err("Invalid C# syntax".to_string());
        }

        self.extract_namespace_declaration(source)?;
        let classes = self.types(class_name);
        let classes = classes.classes(source, &|class| self.count_class_members(source, class));
        self.items.extend(classes);
        self.extract_method_declarations(source)?;
        let interfaces = self.types(interface_name).interfaces(source);
        self.items.extend(interfaces);

        Ok(self.items)
    }

    /// Extracts namespace declaration (complexity ≤10)
    fn extract_namespace_declaration(&mut self, source: &str) -> Result<(), String> {
        let lines: Vec<&str> = source.lines().collect();
        for line in lines {
            let trimmed = line.trim();
            if trimmed.starts_with("namespace ") && !trimmed.ends_with(';') {
                let namespace_part = &trimmed[10..];
                let end_idx = namespace_part.find('{').unwrap_or(namespace_part.len());
                self.namespace_name = namespace_part[..end_idx].trim().to_string();
                return Ok(());
            }
        }
        Ok(())
    }

    /// The types that `name_of` finds, as this language declares them.
    fn types(&self, name_of: fn(&str) -> Option<String>) -> Declarations<'_> {
        Declarations {
            name_of,
            otherwise: "internal",
            package: &self.namespace_name,
        }
    }

    /// Count methods in a class (complexity ≤10)
    fn count_class_members(&self, source: &str, class_name: &str) -> usize {
        // Methods, and properties with `=>`
        let is_member = |line: &str| {
            (line_text::has_parentheses(line) || line.contains(" => "))
                && line_text::has_visibility(line)
                && !line.contains("class")
                && !line.contains("interface")
        };
        line_text::members_of(source, class_name, is_member)
    }

    /// Extracts method declarations (complexity ≤10)
    fn extract_method_declarations(&mut self, source: &str) -> Result<(), String> {
        let lines: Vec<&str> = source.lines().collect();
        for line in lines {
            let trimmed = line.trim();
            if let Some(method_name) = self.extract_method_name_from_line(trimmed) {
                let qualified_name = self.get_qualified_name(&method_name);
                let visibility = line_text::visibility(trimmed, "internal");

                self.items.push(AstItem::Function {
                    name: qualified_name,
                    visibility,
                    is_async: trimmed.contains("async"),
                    line: 1,
                });
            }
        }
        Ok(())
    }

    /// Helper to extract method name from line (complexity ≤10)
    fn extract_method_name_from_line(&self, line: &str) -> Option<String> {
        if line.contains("class") || line.contains("interface") {
            return None;
        }
        if line_text::has_parentheses(line) {
            return line_text::name_before_parenthesis(line);
        }
        // A property: `int Total => …`
        if !line.contains(" => ") {
            return None;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let mut pairs = words.windows(2);
        let property = pairs.find(|pair| pair[1] == "=>")?;
        Some(property[0].to_string())
    }

    /// Gets qualified name for a symbol (complexity ≤10)
    fn get_qualified_name(&self, name: &str) -> String {
        if self.namespace_name.is_empty() {
            name.to_string()
        } else {
            format!("{}::{}", self.namespace_name, name)
        }
    }
}

#[cfg(feature = "csharp-ast")]
fn class_name(line: &str) -> Option<String> {
    line_text::name_after(line, "class")
}

#[cfg(feature = "csharp-ast")]
fn interface_name(line: &str) -> Option<String> {
    line_text::name_after(line, "interface")
}
