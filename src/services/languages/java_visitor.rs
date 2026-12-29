// Java AST visitor implementation methods
// Included from java.rs - NO use imports or #! inner attributes

impl JavaAstVisitor {
    /// Creates a new Java AST visitor
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn new(file_path: &Path) -> Self {
        Self {
            items: Vec::new(),
            _file_path: file_path.to_path_buf(),
            package_name: String::new(),
        }
    }

    /// Analyzes Java source code and extracts AST items (complexity ≤10)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn analyze_java_source(mut self, source: &str) -> Result<Vec<AstItem>, String> {
        if source.trim().is_empty() {
            return Ok(vec![]);
        }

        // Check for basic Java syntax validity
        if source.contains("{{{ !!!") || !line_text::is_plausible(source) {
            return Err("Invalid Java syntax".to_string());
        }

        self.extract_package_declaration(source)?;
        let classes = self.types(class_name);
        let classes = classes.classes(source, &|class| self.count_class_members(source, class));
        self.items.extend(classes);
        self.extract_method_declarations(source)?;
        let interfaces = self.types(interface_name).interfaces(source);
        self.items.extend(interfaces);

        Ok(self.items)
    }

    /// Extracts package declaration (complexity ≤10)
    fn extract_package_declaration(&mut self, source: &str) -> Result<(), String> {
        let lines: Vec<&str> = source.lines().collect();
        for line in lines {
            let trimmed = line.trim();
            if trimmed.starts_with("package ") && trimmed.ends_with(';') {
                let package_part = &trimmed[8..trimmed.len() - 1];
                self.package_name = package_part.trim().to_string();
                return Ok(());
            }
        }
        Ok(())
    }

    /// The types that `name_of` finds, as this language declares them.
    fn types(&self, name_of: fn(&str) -> Option<String>) -> Declarations<'_> {
        Declarations {
            name_of,
            otherwise: "package",
            package: &self.package_name,
        }
    }

    /// Count methods in a class (complexity ≤10)
    fn count_class_members(&self, source: &str, class_name: &str) -> usize {
        // Methods, not constructor calls
        let is_member = |line: &str| {
            line_text::has_parentheses(line)
                && line_text::has_visibility(line)
                && !line.contains("class")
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
                let visibility = line_text::visibility(trimmed, "package");

                self.items.push(AstItem::Function {
                    name: qualified_name,
                    visibility,
                    is_async: false,
                    line: 1,
                });
            }
        }
        Ok(())
    }

    /// Helper to extract method name from line (complexity ≤10)
    fn extract_method_name_from_line(&self, line: &str) -> Option<String> {
        let is_method = line_text::has_parentheses(line) && !line.contains("class");
        is_method.then(|| line_text::name_before_parenthesis(line))?
    }

    /// Gets qualified name for a symbol (complexity ≤10)
    fn get_qualified_name(&self, name: &str) -> String {
        if self.package_name.is_empty() {
            name.to_string()
        } else {
            format!("{}::{}", self.package_name, name)
        }
    }
}

/// Java's types stand in front of their opening brace.
#[cfg(feature = "java-ast")]
fn class_name(line: &str) -> Option<String> {
    line_text::name_after(line, "class").filter(|_| line.contains('{'))
}

#[cfg(feature = "java-ast")]
fn interface_name(line: &str) -> Option<String> {
    line_text::name_after(line, "interface").filter(|_| line.contains('{'))
}
