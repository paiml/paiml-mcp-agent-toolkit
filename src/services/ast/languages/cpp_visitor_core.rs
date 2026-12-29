#[cfg(feature = "cpp-ast")]
impl CppAstVisitor {
    /// Creates a new C++ AST visitor
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn new(file_path: &Path) -> Self {
        // Check if file is a header file

        Self {
            items: Vec::new(),
            _file_path: file_path.to_path_buf(),
            current_namespace: Vec::new(),
        }
    }

    /// Analyzes C++ source code and extracts AST items (complexity ≤10)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn analyze_cpp_source(mut self, source: &str) -> Result<Vec<AstItem>, String> {
        if source.trim().is_empty() {
            return Ok(vec![]);
        }

        self.extract_namespace_declarations(source)?;
        self.extract_class_declarations(source)?;
        self.extract_function_declarations(source)?;
        self.extract_method_declarations(source)?;
        self.extract_enum_declarations(source)?;
        self.extract_typedef_declarations(source)?;
        self.extract_template_declarations(source)?;

        Ok(self.items)
    }

    /// Extracts namespace declarations (complexity ≤10)
    #[allow(clippy::cast_possible_truncation)]
    fn extract_namespace_declarations(&mut self, source: &str) -> Result<(), String> {
        let mut in_namespace = false;
        let mut brace_depth = 0;
        let mut _current_namespace = String::new();

        for line in source.lines() {
            let trimmed = line.trim();

            // Track namespace declarations
            if trimmed.starts_with("namespace ") && !in_namespace {
                if let Some(name) = self.extract_namespace_name(trimmed) {
                    _current_namespace = name;
                    self.current_namespace.push(_current_namespace.clone());
                    in_namespace = true;

                    // No AST item for namespaces yet, just track it for qualification
                }
            }

            // Track opening and closing braces
            brace_depth += trimmed.chars().filter(|&c| c == '{').count() as i32;
            brace_depth -= trimmed.chars().filter(|&c| c == '}').count() as i32;

            // Check if we're exiting a namespace
            if in_namespace && trimmed.contains("}") && brace_depth == 0 {
                in_namespace = false;
                self.current_namespace.pop();
            }
        }
        Ok(())
    }

    /// Extracts class declarations (complexity ≤10)
    #[allow(clippy::cast_possible_truncation)]
    fn extract_class_declarations(&mut self, source: &str) -> Result<(), String> {
        let mut brace_depth = 0;
        // The class that is being read
        let mut open: Option<OpenClass> = None;
        for (number, line) in code_lines(source) {
            let line = line.as_str();
            if open.is_none() {
                open = self.class_declared_in(line, number);
            }
            if let Some(class) = &mut open {
                class.read_line(line);
            }
            brace_depth += brace_balance(line);
            let is_end = line.contains('}') && (brace_depth == 0 || line.ends_with("};"));
            if let Some(class) = open.take_if(|_| is_end) {
                // Use Struct for Class
                self.items.push(AstItem::Struct {
                    name: class.name,
                    visibility: class.visibility.to_string(),
                    fields_count: class.fields_count,
                    derives: Vec::new(),
                    line: class.line,
                });
            }
        }
        Ok(())
    }

    fn class_declared_in(&self, text: &str, line: usize) -> Option<OpenClass> {
        // What is visible in it unless a line says otherwise
        let visibility = match text.split_once(' ')?.0 {
            "class" => "private",
            "struct" => "public",
            _ => return None,
        };
        Some(OpenClass {
            name: self.get_qualified_name(&self.extract_class_name(text)?),
            line,
            visibility,
            fields_count: 0,
        })
    }
}

/// A class or struct whose body is being read.
#[cfg(feature = "cpp-ast")]
struct OpenClass {
    name: String,
    line: usize,
    visibility: &'static str,
    fields_count: usize,
}

#[cfg(feature = "cpp-ast")]
impl OpenClass {
    fn read_line(&mut self, line: &str) {
        let mut modifiers = ["public", "private", "protected"].into_iter();
        let stated = modifiers.find(|word| {
            line.strip_prefix(word)
                .is_some_and(|rest| rest.starts_with(':'))
        });
        self.visibility = stated.unwrap_or(self.visibility);
        // A line that is not a modifier and has a `;` declares a field.
        let is_field = stated.is_none() && !line.starts_with(['{', '}']) && line.contains(';');
        self.fields_count += usize::from(is_field);
    }
}
