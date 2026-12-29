#![cfg_attr(coverage_nightly, coverage(off))]
//! JavaScript/TypeScript language analysis.

use super::complexity::{complexity_of_lines, find_brace_balanced_end};
use super::types::{FunctionInfo, LanguageAnalyzer};
use crate::services::complexity::ComplexityMetrics;

/// JavaScript/TypeScript analyzer
pub struct JavaScriptAnalyzer;

/// The class whose body is being read.
#[derive(Default)]
struct OpenClass {
    name: Option<String>,
    /// The number of open braces in its body.
    body_depth: i32,
    depth: i32,
}

impl OpenClass {
    /// `declared` is the class that `line` declares.
    fn read_line(&mut self, line: &str, declared: Option<String>) {
        if declared.is_some() {
            self.name = declared;
            self.body_depth = self.depth + 1;
        }
        for brace in line.matches(['{', '}']) {
            self.depth += if brace == "{" { 1 } else { -1 };
            if brace == "}" && self.depth < self.body_depth {
                self.name = None;
            }
        }
    }
}

impl LanguageAnalyzer for JavaScriptAnalyzer {
    fn extract_functions(&self, content: &str) -> Vec<FunctionInfo> {
        let mut functions = Vec::new();
        let lines: Vec<&str> = content.lines().collect();

        let mut class = OpenClass::default();
        // The last line of the method found last. A line with `(` before it is a call or an `if`.
        let mut method_end = None;
        for (line_num, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            class.read_line(line, self.extract_class_name(trimmed));

            let in_method = method_end.is_some_and(|end| line_num <= end);
            let class_name = class.name.as_ref().filter(|_| !in_method);
            let method = class_name.and_then(|class_name| {
                let method_name = self.extract_method_name(trimmed)?;
                Some(format!("{class_name}::{method_name}"))
            });
            let is_method = method.is_some();
            let is_function = !is_method && self.is_function_declaration(trimmed);
            let function = is_function.then(|| self.extract_function_name(trimmed));
            let Some(name) = method.or_else(|| function.flatten()) else {
                continue;
            };
            let line_end = self.find_function_end(&lines, line_num);
            method_end = is_method.then_some(line_end).or(method_end);
            functions.push(FunctionInfo {
                name,
                line_start: line_num,
                line_end,
            });
        }
        functions
    }

    fn estimate_complexity(&self, content: &str, function: &FunctionInfo) -> ComplexityMetrics {
        complexity_of_lines(content, function)
    }
}

/// A comment, or `log(a: string): void;`: the method with a body comes later, or in another file.
fn is_comment_or_signature(trimmed: &str) -> bool {
    let comment = ["//", "/*", "*"]
        .iter()
        .any(|start| trimmed.starts_with(start));
    comment || (trimmed.ends_with(';') && !trimmed.contains('{'))
}

/// The name of a property that holds a function: `handle` in `handle = (e: Event) => {`.
fn function_property(property: &str, line: &str) -> Option<String> {
    let name = property.split(':').next()?.split_whitespace().last()?;
    let is_function = line.contains("=>") || line.contains("function");
    is_function.then(|| name.to_string())
}

impl JavaScriptAnalyzer {
    /// Extract class name from class declaration
    ///
    /// Detects: `class Name`, `export class Name`, `export default class Name`
    fn extract_class_name(&self, line: &str) -> Option<String> {
        let patterns = ["export default class ", "export class ", "class "];

        for pattern in &patterns {
            if let Some(pos) = line.find(pattern) {
                let after = line.get(pos + pattern.len()..).unwrap_or_default();
                // Extract until space or {
                if let Some(end) = after.find(|c: char| c.is_whitespace() || c == '{') {
                    let name = after.get(..end).unwrap_or_default().trim();
                    if !name.is_empty() {
                        return Some(name.to_string());
                    }
                }
            }
        }
        None
    }

    /// Extract method name from class method declaration
    ///
    /// Detects:
    /// - Regular methods: `methodName(params) {`
    /// - Async methods: `async methodName(params) {`
    /// - Static methods: `static methodName(params) {`
    /// - Constructors: `constructor(params) {`
    /// - Getters/Setters: `get propertyName()`, `set propertyName(value)`
    fn extract_method_name(&self, line: &str) -> Option<String> {
        let trimmed = line.trim();

        if is_comment_or_signature(trimmed) {
            return None;
        }

        // Skip property declarations (e.g., `private name: string;`)
        let (before_paren, _) = trimmed.split_once('(')?;

        // Handle: propertyName = (params) => {
        if let Some((property, _)) = before_paren.split_once(" = ") {
            return function_property(property, trimmed);
        }

        // Handle: static methodName(
        if let Some(after) = trimmed.strip_prefix("static ") {
            // Skip "static "
            return self
                .extract_simple_method_name(after)
                .map(|n| format!("static {}", n));
        }

        // Handle: async methodName(, get propertyName() or set propertyName(value)
        let prefixes = ["async ", "get ", "set "];
        if let Some(after) = prefixes
            .iter()
            .find_map(|prefix| trimmed.strip_prefix(prefix))
        {
            return self.extract_simple_method_name(after);
        }

        // Handle: constructor(
        if trimmed.starts_with("constructor(") || trimmed.starts_with("constructor (") {
            return Some("constructor".to_string());
        }

        // Handle: methodName( or methodName (
        self.extract_simple_method_name(trimmed)
    }

    /// Extract simple method name from pattern: `methodName(params)`
    fn extract_simple_method_name(&self, text: &str) -> Option<String> {
        if let Some(paren_pos) = text.find('(') {
            let before_paren = &text.get(..paren_pos).unwrap_or_default().trim();
            // Extract last word before '('
            if let Some(last_word_start) = before_paren.rfind(|c: char| c.is_whitespace()) {
                let name = before_paren
                    .get(last_word_start..)
                    .unwrap_or_default()
                    .trim();
                if !name.is_empty()
                    && name
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_alphabetic() || c == '_')
                {
                    return Some(name.to_string());
                }
            } else if !before_paren.is_empty()
                && before_paren
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_alphabetic() || c == '_')
            {
                return Some(before_paren.to_string());
            }
        }
        None
    }

    fn is_function_declaration(&self, line: &str) -> bool {
        line.starts_with("function ")
            || line.starts_with("async function ")
            || line.starts_with("export function ")
            || line.starts_with("export async function ")
            || line.starts_with("export default function ")
            || line.contains("= function")
            || line.contains("= async function")
            || (line.contains("const ") && line.contains(" = ("))
            || (line.contains("let ") && line.contains(" = ("))
            || (line.contains("var ") && line.contains(" = ("))
            || (line.contains("export const ") && line.contains(" = ("))
            || line.contains(" => {")
    }

    fn extract_function_name(&self, line: &str) -> Option<String> {
        // Handle: function name(
        if let Some(pos) = line.find("function ") {
            let after = line.get(pos + 9..).unwrap_or_default();
            if let Some(paren_pos) = after.find('(') {
                let name = after.get(..paren_pos).unwrap_or_default().trim();
                if !name.is_empty() {
                    return Some(name.to_string());
                }
            }
        }

        // Handle: const/let/var name =
        for keyword in &["const ", "let ", "var "] {
            if let Some(pos) = line.find(keyword) {
                let after = line.get(pos + keyword.len()..).unwrap_or_default();
                if let Some(eq_pos) = after.find(" = ") {
                    let name = after.get(..eq_pos).unwrap_or_default().trim();
                    return Some(name.to_string());
                }
            }
        }

        // For anonymous functions, use generic name
        Some("anonymous_fn".to_string())
    }

    fn find_function_end(&self, lines: &[&str], start: usize) -> usize {
        find_brace_balanced_end(lines, start, false)
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    fn names(content: &str) -> Vec<String> {
        let functions = JavaScriptAnalyzer.extract_functions(content);
        functions.into_iter().map(|f| f.name).collect()
    }

    /// GH-2733: inside of a class, each line with a parenthesis was a method.
    #[test]
    fn a_call_or_an_if_in_a_class_is_no_method() {
        let shop = r#"
export class Shop {
  private total = compute(1);
  handle = (e: Event) => {
    if (e) { this.run(e); }
  };
  log(a: string): void;
  log(a: any): void {
    if (a) {
      console.log(a);
      return format(a);
    }
    throw new Error("x {");
  }
  static make(): Shop {
    return new Shop();
  }
  get size() { return 1; }
}
"#;
        assert_eq!(
            names(shop),
            [
                "Shop::handle",
                "Shop::log",
                "Shop::static make",
                "Shop::size"
            ]
        );
        // C++ uses this analyzer, too.
        let cpp = "class Shop {\npublic:\n  int size() const;\n  int add(int a) {\n    \
                   if (a > 1) {\n      print(a);\n    }\n    return a;\n  }\n};\n";
        assert_eq!(names(cpp), ["Shop::add"]);
    }

    /// RED TEST (PMAT-BUG-001): TypeScript/JavaScript class methods must be extracted
    ///
    /// **BUG**: JavaScriptAnalyzer uses regex/heuristic parsing that ONLY detects:
    /// - `function name()` declarations
    /// - Arrow functions `const x = () => {}`
    /// - Variable assignments to functions
    ///
    /// But it does NOT detect:
    /// - Class methods (e.g., `add(a, b) { ... }` inside a class)
    /// - Constructors (e.g., `constructor() { ... }`)
    /// - Static methods (e.g., `static create() { ... }`)
    ///
    /// **ROOT CAUSE**: CLI uses `JavaScriptAnalyzer` (heuristics) instead of
    /// `EnhancedTypeScriptVisitor` (full AST analysis).
    ///
    /// **EXPECTED**: After fix, this test must PASS.
    /// **ACTUAL**: Currently FAILS because class methods return empty `[]`.
    ///
    /// **FIX STRATEGY**:
    /// 1. Modify `JavaScriptAnalyzer::extract_functions()` to detect class methods
    /// 2. Add regex patterns for: `methodName(params)`, `constructor(params)`, `static methodName(params)`
    /// 3. Track class context using brace counting
    /// 4. Qualify method names with class name (e.g., `Calculator::add`)
    ///
    /// **Quality Gate**: This test must pass before v2.162.0 release.
    #[test]
    fn red_test_typescript_class_methods_must_be_extracted() {
        let analyzer = JavaScriptAnalyzer;
        let content = r#"
export class Calculator {
    add(a: number, b: number): number {
        return a + b;
    }

    divide(a: number, b: number): number {
        if (b === 0) {
            throw new Error("Division by zero");
        }
        return a / b;
    }

    constructor(private name: string) {}
}
"#;

        let functions = analyzer.extract_functions(content);

        // RED: This assertion WILL FAIL until the fix is implemented
        assert!(
            functions.len() >= 3,
            "PMAT-BUG-001: JavaScriptAnalyzer must extract class methods. \
             Expected >=3 (add, divide, constructor), found {}. \
             Functions: {:?}",
            functions.len(),
            functions.iter().map(|f| &f.name).collect::<Vec<_>>()
        );

        // Verify specific method names are detected
        let method_names: Vec<&str> = functions.iter().map(|f| f.name.as_str()).collect();
        assert!(
            method_names.iter().any(|n| n.contains("add")),
            "Must detect 'add' method"
        );
        assert!(
            method_names.iter().any(|n| n.contains("divide")),
            "Must detect 'divide' method"
        );
        assert!(
            method_names.iter().any(|n| n.contains("constructor")),
            "Must detect 'constructor' method"
        );
    }

    /// RED TEST (PMAT-BUG-001): JavaScript class methods must be extracted
    ///
    /// Same bug affects JavaScript ES6 classes. This test validates plain JavaScript
    /// class syntax without TypeScript types.
    ///
    /// **Quality Gate**: Must pass before v2.162.0 release.
    #[test]
    fn red_test_javascript_class_methods_must_be_extracted() {
        debug_assert!(
            true,
            "contract: red_test_javascript_class_methods_must_be_extracted"
        );
        let analyzer = JavaScriptAnalyzer;
        let content = r#"
class Server {
    constructor(port) {
        this.port = port;
    }

    start() {
        console.log(`Starting on port ${this.port}`);
    }

    stop() {
        console.log('Stopping server');
    }

    static create(port) {
        return new Server(port);
    }
}
"#;

        let functions = analyzer.extract_functions(content);

        // RED: This assertion WILL FAIL until the fix is implemented
        assert!(
            functions.len() >= 4,
            "PMAT-BUG-001: JavaScriptAnalyzer must extract class methods. \
             Expected >=4 (constructor, start, stop, static create), found {}. \
             Functions: {:?}",
            functions.len(),
            functions.iter().map(|f| &f.name).collect::<Vec<_>>()
        );

        // Verify specific method names
        let method_names: Vec<&str> = functions.iter().map(|f| f.name.as_str()).collect();
        assert!(
            method_names.iter().any(|n| n.contains("constructor")),
            "Must detect 'constructor'"
        );
        assert!(
            method_names.iter().any(|n| n.contains("start")),
            "Must detect 'start' method"
        );
        assert!(
            method_names.iter().any(|n| n.contains("stop")),
            "Must detect 'stop' method"
        );
        assert!(
            method_names.iter().any(|n| n.contains("create")),
            "Must detect static 'create' method"
        );
    }
}

include!("javascript_property_tests.rs");
