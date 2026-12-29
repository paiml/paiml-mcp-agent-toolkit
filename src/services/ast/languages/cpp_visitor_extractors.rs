#[cfg(feature = "cpp-ast")]
impl CppAstVisitor {
    /// Extracts function declarations (complexity ≤10)
    #[allow(clippy::cast_possible_truncation)]
    fn extract_function_declarations(&mut self, source: &str) -> Result<(), String> {
        let mut namespaces: Vec<String> = Vec::new();
        let mut brace_depth = 0;
        // The depth inside the class that is being read, or 0
        let mut class_depth = 0;
        for (line, text) in code_lines(source) {
            let text = text.as_str();
            if text.starts_with("namespace ") {
                namespaces.extend(self.extract_namespace_name(text));
            }
            if text.starts_with("class ") || text.starts_with("struct ") {
                class_depth = brace_depth + 1;
            }
            brace_depth += brace_balance(text);
            if brace_depth < class_depth {
                class_depth = 0;
            }
            if text.contains('}') && brace_depth < namespaces.len() as i32 {
                namespaces.pop();
            }

            // Methods are read on their own.
            let is_method = class_depth > 0 || self.is_class_method(text);
            if is_method || !self.is_function_declaration(text) {
                continue;
            }
            if let Ok(name) = self.extract_function_name(text) {
                let path: Vec<&str> = namespaces
                    .iter()
                    .chain([&name])
                    .map(String::as_str)
                    .collect();
                self.items.push(AstItem::Function {
                    name: path.join("::"),
                    visibility: visibility(text),
                    is_async: is_async(text),
                    line,
                });
            }
        }
        Ok(())
    }

    /// Extracts class method declarations (complexity ≤10)
    #[allow(clippy::cast_possible_truncation)]
    fn extract_method_declarations(&mut self, source: &str) -> Result<(), String> {
        let mut brace_depth = 0;
        // Name of the class that is being read and the visibility at this line
        let mut class: Option<(String, &str)> = None;
        for (line, text) in code_lines(source) {
            let text = text.as_str();
            let unstated = [("class ", "private"), ("struct ", "public")];
            let unstated = unstated
                .iter()
                .find(|(keyword, _)| text.starts_with(keyword));
            if let (None, Some((_, visibility))) = (&class, unstated) {
                let name = self.extract_class_name(text);
                class = name.map(|name| (self.get_qualified_name(&name), *visibility));
            }

            if let Some((class_name, visibility)) = &mut class {
                let mut modifiers = ["public", "private", "protected"].into_iter();
                let is_stated = |word: &&str| {
                    text.strip_prefix(word)
                        .is_some_and(|rest| rest.starts_with(':'))
                };
                *visibility = modifiers.find(is_stated).unwrap_or(*visibility);
                if self.is_function_declaration(text) {
                    if let Ok(name) = self.extract_function_name(text) {
                        // Use Function for Method
                        self.items.push(AstItem::Function {
                            name: format!("{class_name}::{name}"),
                            visibility: method_visibility(visibility, text),
                            is_async: is_async(text),
                            line,
                        });
                    }
                }
            }

            brace_depth += brace_balance(text);
            if text.contains('}') && (brace_depth == 0 || text.ends_with("};")) {
                class = None;
            }
        }
        Ok(())
    }

    /// Extracts enum declarations (complexity ≤10)
    #[allow(clippy::cast_possible_truncation)]
    fn extract_enum_declarations(&mut self, source: &str) -> Result<(), String> {
        // Track namespace context while parsing
        let mut namespace_stack: Vec<String> = Vec::new();
        let mut brace_depth = 0;

        for (line_num, line) in source.lines().enumerate() {
            let trimmed = line.trim();

            // Track namespace declarations
            if trimmed.starts_with("namespace ") {
                if let Some(ns_name) = self.extract_namespace_name(trimmed) {
                    namespace_stack.push(ns_name);
                }
            }

            // Track brace depth
            brace_depth += trimmed.chars().filter(|&c| c == '{').count() as i32;
            brace_depth -= trimmed.chars().filter(|&c| c == '}').count() as i32;

            // Check for closing namespace
            if trimmed.contains("}")
                && !namespace_stack.is_empty()
                && brace_depth < namespace_stack.len() as i32
            {
                namespace_stack.pop();
            }

            if (trimmed.starts_with("enum ") || trimmed.starts_with("enum class "))
                && trimmed.contains("{")
            {
                if let Some(name) = self.extract_enum_name(trimmed) {
                    // Build qualified name with current namespace
                    let qualified_name = if !namespace_stack.is_empty() {
                        format!("{}::{}", namespace_stack.join("::"), name)
                    } else {
                        name
                    };

                    // Count enum variants (simplified)
                    let variants_count = self.count_enum_variants(source, line_num);

                    self.items.push(AstItem::Enum {
                        name: qualified_name,
                        visibility: "public".to_string(),
                        variants_count,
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

            // Check for typedef and using declarations
            if trimmed.starts_with("typedef ")
                || (trimmed.starts_with("using ") && trimmed.contains("="))
            {
                if let Some(name) = if trimmed.starts_with("typedef ") {
                    super::declared_names::typedef_name(trimmed)
                } else {
                    self.extract_using_name(trimmed)
                } {
                    let qualified_name = self.get_qualified_name(&name);

                    // Use Struct for TypeAlias
                    self.items.push(AstItem::Struct {
                        name: qualified_name,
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

    /// Extracts template declarations (complexity ≤10)
    fn extract_template_declarations(&mut self, source: &str) -> Result<(), String> {
        let is_template =
            |line: &str| line.starts_with("template<") || line.starts_with("template <");
        let lines: Vec<&str> = source.lines().map(str::trim).collect();
        for (line_num, pair) in lines.windows(2).enumerate() {
            let declared = pair[1];
            if !is_template(pair[0]) || is_template(declared) {
                continue;
            }
            let line = line_num + 1;
            if declared.starts_with("class ") || declared.starts_with("struct ") {
                if let Some(name) = self.extract_class_name(declared) {
                    // Use Struct for GenericType
                    self.items.push(AstItem::Struct {
                        name: self.get_qualified_name(&name),
                        visibility: "public".to_string(),
                        fields_count: 0,
                        derives: Vec::new(),
                        line,
                    });
                }
            } else if self.is_function_declaration(declared) {
                if let Ok(name) = self.extract_function_name(declared) {
                    self.items.push(AstItem::Function {
                        name: format!("template::{}", self.get_qualified_name(&name)),
                        visibility: "public".to_string(),
                        is_async: false,
                        line,
                    });
                }
            }
        }
        Ok(())
    }

    /// Counts enum variants (complexity ≤10)
    #[allow(clippy::cast_possible_truncation)]
    fn count_enum_variants(&self, source: &str, enum_start_line: usize) -> usize {
        let mut in_enum = false;
        let mut brace_depth = 0;
        let mut variant_count = 0;

        for (i, line) in source.lines().enumerate().skip(enum_start_line) {
            let trimmed = line.trim();

            // Find the enum start
            if i == enum_start_line && trimmed.contains("{") {
                in_enum = true;
            }

            // Track brace depth
            brace_depth += trimmed.chars().filter(|&c| c == '{').count() as i32;
            brace_depth -= trimmed.chars().filter(|&c| c == '}').count() as i32;

            // Count variants
            if in_enum && trimmed.contains(",") {
                // Each comma represents a variant (except trailing comma)
                variant_count += trimmed.chars().filter(|&c| c == ',').count();
            }

            // Exit when enum is closed
            if in_enum && trimmed.contains("}") && brace_depth == 0 {
                // Add 1 for the last variant (after the last comma)
                variant_count += 1;
                break;
            }
        }

        // Ensure at least 1 variant
        std::cmp::max(1, variant_count)
    }
}

/// Whether a function is a coroutine (C++20).
#[cfg(feature = "cpp-ast")]
fn is_async(line: &str) -> bool {
    line.contains("async ") || line.contains("co_await ")
}

/// The visibility of a method, with the first of its modifiers.
#[cfg(feature = "cpp-ast")]
fn method_visibility(visibility: &str, line: &str) -> String {
    let modifiers = [
        ("virtual ", "_virtual"),
        ("static ", "_static"),
        (" const", "_const"),
    ];
    let modifier = modifiers.iter().find(|(word, _)| line.contains(word));
    format!("{visibility}{}", modifier.map_or("", |(_, suffix)| suffix))
}
