#[cfg(feature = "cpp-ast")]
impl CppAstVisitor {
    /// Checks if a line is a function declaration (complexity ≤10)
    fn is_function_declaration(&self, line: &str) -> bool {
        let Some((before, _)) = line.split_once('(') else {
            return false;
        };
        // A directive, a control statement, or a value: `int result = add(5, 3);`
        let is_other = ["#", "if", "while", "for"]
            .iter()
            .any(|start| line.starts_with(start));
        if is_other || before.contains('=') {
            return false;
        }
        // Common return types and modifiers
        const WORDS: [&str; 13] = [
            "void ",
            "int ",
            "char ",
            "float ",
            "double ",
            "auto ",
            "bool ",
            "string ",
            "static ",
            "inline ",
            "virtual ",
            "explicit ",
            "constexpr ",
        ];
        // Also function pointers and constructors/destructors
        let is_member = ["*", "~", "::"].iter().any(|part| line.contains(part));
        WORDS.iter().any(|word| line.contains(word)) || line.contains(')') && is_member
    }

    /// Checks if a function declaration is a class method (complexity ≤10)
    fn is_class_method(&self, line: &str) -> bool {
        // Class methods have :: in their name
        line.contains("::") && line.contains("(")
    }

    /// Extracts function name from declaration line (complexity ≤10)
    fn extract_function_name(&self, line: &str) -> Result<String, String> {
        // Handle method with :: scope resolution
        if line.contains("::") {
            let parts: Vec<&str> = line.split("::").collect();
            let after_scope = parts.last().unwrap_or(&"");

            // Get text before opening parenthesis
            let before_paren = after_scope.split('(').next().unwrap_or("");

            // Get last word which should be the function name
            let name = before_paren.split_whitespace().last().unwrap_or("");

            if !name.is_empty() {
                return Ok(name.to_string());
            }
        } else {
            // Regular function
            let before_paren = line.split('(').next().unwrap_or("");
            let words: Vec<&str> = before_paren.split_whitespace().collect();

            if !words.is_empty() {
                return Ok(words.last().unwrap_or(&"").to_string());
            }
        }

        Err("Could not extract function name".to_string())
    }

    /// Extracts class name from declaration line (complexity ≤10)
    fn extract_class_name(&self, line: &str) -> Option<String> {
        let words: Vec<&str> = line.split_whitespace().collect();

        // Find the word after "class" or "struct"
        for (i, word) in words.iter().enumerate() {
            if (*word == "class" || *word == "struct") && i + 1 < words.len() {
                let next_word = words[i + 1];
                // Strip any trailing characters like { or : for inheritance
                let name = next_word.trim_end_matches(['{', ':', ';']).to_string();

                if !name.is_empty() {
                    return Some(name);
                }
            }
        }
        None
    }

    /// Extracts namespace name from declaration line (complexity ≤10)
    fn extract_namespace_name(&self, line: &str) -> Option<String> {
        let words: Vec<&str> = line.split_whitespace().collect();

        // Find the word after "namespace"
        for (i, word) in words.iter().enumerate() {
            if *word == "namespace" && i + 1 < words.len() {
                let next_word = words[i + 1];
                // Strip any trailing characters like {
                let name = next_word.trim_end_matches(['{', ';']).to_string();

                if !name.is_empty() {
                    return Some(name);
                }
            }
        }
        None
    }

    /// Extracts enum name from declaration line (complexity ≤10)
    fn extract_enum_name(&self, line: &str) -> Option<String> {
        // Both "enum Foo" and "enum class Foo"
        let words = line.split_whitespace().skip_while(|word| *word != "enum");
        let mut names = words.skip(1).skip_while(|word| *word == "class");
        let name = names.next()?.trim_end_matches(['{', ':', ';']);
        (!name.is_empty()).then(|| name.to_string())
    }

    /// Extracts 'using' alias name (C++11 style typedef) (complexity ≤10)
    fn extract_using_name(&self, line: &str) -> Option<String> {
        // For "using Alias = Type;", extract "Alias"
        if line.contains("=") {
            let parts: Vec<&str> = line.split('=').collect();
            if !parts.is_empty() {
                let name_part = parts[0].trim();
                if name_part.starts_with("using ") {
                    let name = name_part.trim_start_matches("using ").trim().to_string();

                    if !name.is_empty() {
                        return Some(name);
                    }
                }
            }
        }
        None
    }

    /// Gets qualified name for a symbol (complexity ≤10)
    fn get_qualified_name(&self, name: &str) -> String {
        let namespaces = self.current_namespace.iter().map(String::as_str);
        let path: Vec<&str> = namespaces.chain([name]).collect();
        path.join("::")
    }
}
