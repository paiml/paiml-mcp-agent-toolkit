#![cfg_attr(coverage_nightly, coverage(off))]
//! Unconditional lightweight complexity analyzers for Swift and Kotlin (#2367).
//!
//! Works without external tree-sitter feature flags (`swift-ast`/`kotlin-ast`)
//! so `pmat analyze complexity` and `pmat review` produce accurate function
//! boundaries and branch counts on `.swift`, `.kt`, and `.kts` files out of
//! the box.

use super::complexity::find_brace_balanced_end;
use super::types::{FunctionInfo, LanguageAnalyzer};
use crate::services::complexity::ComplexityMetrics;

/// Swift language analyzer (`func`, `init`, `deinit`, `guard`, `switch`, `??`).
pub struct SwiftAnalyzer;

/// Kotlin language analyzer (`fun`, expression bodies, `when`, `?:`).
pub struct KotlinAnalyzer;

const SWIFT_MODIFIERS: &[&str] = &[
    "public",
    "private",
    "fileprivate",
    "internal",
    "open",
    "static",
    "class",
    "override",
    "mutating",
    "nonmutating",
    "final",
    "convenience",
    "required",
    "nonisolated",
    "async",
];

const KOTLIN_MODIFIERS: &[&str] = &[
    "public",
    "private",
    "protected",
    "internal",
    "override",
    "open",
    "final",
    "abstract",
    "suspend",
    "inline",
    "noinline",
    "crossinline",
    "infix",
    "operator",
    "tailrec",
    "external",
    "actual",
    "expect",
];

/// Strip leading `@Attribute(...)` tokens and language modifier keywords.
fn strip_modifiers<'a>(mut s: &'a str, modifiers: &[&str]) -> &'a str {
    loop {
        s = s.trim_start();
        if let Some(after_at) = s.strip_prefix('@') {
            s = skip_attribute(after_at);
            continue;
        }
        let Some(next) = strip_one_modifier(s, modifiers) else {
            return s;
        };
        s = next;
    }
}

fn skip_attribute(after_at: &str) -> &str {
    let mut rest =
        after_at.trim_start_matches(|c: char| c.is_alphanumeric() || c == '_' || c == '.');
    if let Some(in_paren) = rest.strip_prefix('(') {
        if let Some(close) = in_paren.find(')') {
            rest = &in_paren[close + 1..];
        }
    }
    rest
}

fn strip_one_modifier<'a>(s: &'a str, modifiers: &[&str]) -> Option<&'a str> {
    for &m in modifiers {
        if let Some(rest) = s.strip_prefix(m) {
            if rest.starts_with(char::is_whitespace) {
                return Some(rest);
            }
        }
    }
    None
}

fn extract_ident(s: &str) -> Option<String> {
    let name: String = s
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.')
        .collect();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

/// What follows the signature of a function.
enum Body {
    /// `{`, on this line.
    Block(usize),
    /// `= value`, in Kotlin.
    Expression,
    /// Nothing: a method of an interface, a protocol or an abstract class.
    Missing,
}

/// Looks for the body of the function that begins on line `start`. The next line belongs
/// to the signature only inside of its brackets, or if it begins with one of `GOES_ON`.
fn body(lines: &[&str], start: usize, expressions: bool) -> Body {
    const GOES_ON: [&str; 7] = ["{", ":", "=", "->", "where", "throws", "async"];
    let mut depth = 0;
    for (at, line) in lines.iter().enumerate().skip(start) {
        let code = line.split("//").next().unwrap_or_default().trim();
        if at > start && depth == 0 && !GOES_ON.iter().any(|word| code.starts_with(word)) {
            return Body::Missing;
        }
        match body_mark(code, &mut depth, expressions) {
            Some('{') => return Body::Block(at),
            Some(_) => return Body::Expression,
            None => {}
        }
    }
    Body::Missing
}

/// The first `{`, or `=` if `expressions`, outside of brackets. `depth` counts the open ones.
fn body_mark(code: &str, depth: &mut i32, expressions: bool) -> Option<char> {
    code.chars().find(|c| {
        match c {
            '(' | '[' => *depth += 1,
            ')' | ']' => *depth -= 1,
            _ => {}
        }
        *depth == 0 && (*c == '{' || expressions && *c == '=')
    })
}

fn is_comment_or_blank(trimmed: &str) -> bool {
    trimmed.is_empty()
        || trimmed.starts_with("//")
        || trimmed.starts_with("/*")
        || trimmed.starts_with('*')
}

fn is_swift_branch(trimmed: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "if ", "if(", "guard ", "else if ", "while ", "for ", "switch ", "case ", "catch ",
    ];
    PREFIXES.iter().any(|p| trimmed.starts_with(p))
        || trimmed.contains(" if ")
        || trimmed.contains(" catch ")
        || trimmed.contains(" catch{")
}

fn is_kotlin_branch(trimmed: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "if ", "if(", "else if ", "when ", "when(", "when{", "while ", "for ", "for(", "catch ",
        "catch(",
    ];
    PREFIXES.iter().any(|p| trimmed.starts_with(p))
        || trimmed.contains(" if ")
        || trimmed.contains(" when ")
        || trimmed.contains(" catch ")
        || trimmed.contains(" catch(")
}

fn count_boolean_ops(trimmed: &str, coalescing: &str) -> u16 {
    let ops = trimmed.matches("&&").count()
        + trimmed.matches("||").count()
        + trimmed.matches(coalescing).count();
    ops.min(16) as u16
}

fn estimate_brace_complexity(
    content: &str,
    function: &FunctionInfo,
    is_branch: fn(&str) -> bool,
    coalescing: &str,
) -> ComplexityMetrics {
    let lines: Vec<&str> = content.lines().collect();
    if lines.is_empty() {
        return ComplexityMetrics::default();
    }
    let end = function.line_end.min(lines.len().saturating_sub(1));
    let start = function.line_start.min(end);
    let func_lines = &lines[start..=end];

    let mut cyclomatic: u16 = 1;
    let mut cognitive: u16 = 0;
    let mut nesting: u8 = 0;
    let mut max_nesting: u8 = 0;

    for line in func_lines {
        let trimmed = line.trim();
        if is_comment_or_blank(trimmed) {
            continue;
        }
        if is_branch(trimmed) {
            cyclomatic = cyclomatic.saturating_add(1);
            // The first block is the function itself.
            cognitive = cognitive.saturating_add(u16::from(nesting).max(1));
        }
        let bool_ops = count_boolean_ops(trimmed, coalescing);
        if bool_ops > 0 {
            cyclomatic = cyclomatic.saturating_add(bool_ops);
            cognitive = cognitive.saturating_add(bool_ops);
        }
        nesting = nesting.saturating_add(trimmed.matches('{').count() as u8);
        nesting = nesting.saturating_sub(trimmed.matches('}').count() as u8);
        max_nesting = max_nesting.max(nesting);
    }

    ComplexityMetrics {
        cyclomatic: cyclomatic.min(255),
        cognitive: cognitive.min(255),
        nesting_max: max_nesting.saturating_sub(1),
        lines: func_lines.len().min(u16::MAX as usize) as u16,
        halstead: None,
    }
}

impl SwiftAnalyzer {
    fn extract_swift_name(trimmed: &str) -> Option<String> {
        if is_comment_or_blank(trimmed) {
            return None;
        }
        let body = strip_modifiers(trimmed, SWIFT_MODIFIERS);
        if let Some(rest) = body.strip_prefix("func ") {
            return extract_ident(rest.trim_start());
        }
        if body.starts_with("init(") || body.starts_with("init?(") || body.starts_with("init!(") {
            return Some("init".to_string());
        }
        if body.starts_with("deinit") {
            return Some("deinit".to_string());
        }
        None
    }
}

impl LanguageAnalyzer for SwiftAnalyzer {
    fn extract_functions(&self, content: &str) -> Vec<FunctionInfo> {
        let lines: Vec<&str> = content.lines().collect();
        let mut functions = Vec::new();
        for (line_num, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            if let Some(name) = Self::extract_swift_name(trimmed) {
                let Body::Block(brace_line) = body(&lines, line_num, false) else {
                    continue;
                };
                let line_end = find_brace_balanced_end(&lines, brace_line, false);
                functions.push(FunctionInfo {
                    name,
                    line_start: line_num,
                    line_end,
                });
            }
        }
        functions
    }

    fn estimate_complexity(&self, content: &str, function: &FunctionInfo) -> ComplexityMetrics {
        estimate_brace_complexity(content, function, is_swift_branch, "??")
    }
}

impl KotlinAnalyzer {
    fn extract_kotlin_name(trimmed: &str) -> Option<String> {
        if is_comment_or_blank(trimmed) {
            return None;
        }
        let body = strip_modifiers(trimmed, KOTLIN_MODIFIERS);
        let rest = body.strip_prefix("fun ")?.trim_start();
        let after_generics = skip_leading_generics(rest);
        // `fun interface Name {` is a type
        extract_ident(after_generics).filter(|name| name != "interface")
    }

    fn find_expression_end(lines: &[&str], start: usize) -> usize {
        for (idx, line) in lines.iter().enumerate().skip(start + 1) {
            let trimmed = line.trim();
            if trimmed.is_empty()
                || trimmed.starts_with('}')
                || Self::extract_kotlin_name(trimmed).is_some()
            {
                return idx.saturating_sub(1).max(start);
            }
        }
        lines.len().saturating_sub(1)
    }
}

fn skip_leading_generics(s: &str) -> &str {
    if !s.starts_with('<') {
        return s;
    }
    let mut depth: usize = 0;
    for (idx, ch) in s.char_indices() {
        match ch {
            '<' => depth += 1,
            '>' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return s[idx + 1..].trim_start();
                }
            }
            _ => {}
        }
    }
    s
}

impl LanguageAnalyzer for KotlinAnalyzer {
    fn extract_functions(&self, content: &str) -> Vec<FunctionInfo> {
        let lines: Vec<&str> = content.lines().collect();
        let mut functions = Vec::new();
        for (line_num, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            if let Some(name) = Self::extract_kotlin_name(trimmed) {
                let line_end = match body(&lines, line_num, true) {
                    Body::Block(brace_line) => find_brace_balanced_end(&lines, brace_line, false),
                    Body::Expression => Self::find_expression_end(&lines, line_num),
                    Body::Missing => continue,
                };
                functions.push(FunctionInfo {
                    name,
                    line_start: line_num,
                    line_end,
                });
            }
        }
        functions
    }

    fn estimate_complexity(&self, content: &str, function: &FunctionInfo) -> ComplexityMetrics {
        estimate_brace_complexity(content, function, is_kotlin_branch, "?:")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swift_analyzer_extracts_functions_and_inits() {
        let src = r#"
@MainActor
public final class Session {
    public init?(token: String?) {
        guard let t = token else { return nil }
        _ = t
    }

    public func fetch(url: String?) async throws -> String {
        guard let u = url else { return "" }
        if u.isEmpty || u == "none" {
            return u ?? "fallback"
        }
        return u
    }

    deinit {
    }
}
"#;
        let analyzer = SwiftAnalyzer;
        let fns = analyzer.extract_functions(src);
        let names: Vec<&str> = fns.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, vec!["init", "fetch", "deinit"]);

        let fetch = fns
            .iter()
            .find(|f| f.name == "fetch")
            .expect("fetch function present");
        let metrics = analyzer.estimate_complexity(src, fetch);
        // base 1 + guard + if + || + ?? = 5
        assert!(
            metrics.cyclomatic >= 5,
            "expected cyclomatic >= 5, got {}",
            metrics.cyclomatic
        );
    }

    #[test]
    fn kotlin_analyzer_extracts_functions_generics_and_expression_bodies() {
        let src = r#"
class Repo {
    suspend fun <T> load(id: String?): T? {
        val key = id ?: return null
        return when (key) {
            "a" -> null
            else -> if (key.isNotEmpty() && key != "bad") null else null
        }
    }

    private fun String.isValid(): Boolean = this.isNotBlank() && this.length > 1
}
"#;
        let analyzer = KotlinAnalyzer;
        let fns = analyzer.extract_functions(src);
        let names: Vec<&str> = fns.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, vec!["load", "String.isValid"]);

        let load = fns
            .iter()
            .find(|f| f.name == "load")
            .expect("load function present");
        let metrics = analyzer.estimate_complexity(src, load);
        // base 1 + ?: + when + if + && = 5
        assert!(
            metrics.cyclomatic >= 5,
            "expected cyclomatic >= 5, got {}",
            metrics.cyclomatic
        );
    }

    /// Name, first and last line of each function, counted from 1.
    fn found(analyzer: &dyn LanguageAnalyzer, src: &str) -> Vec<(String, usize, usize)> {
        let functions = analyzer.extract_functions(src).into_iter();
        functions
            .map(|f| (f.name, f.line_start + 1, f.line_end + 1))
            .collect()
    }

    fn lines(expected: &[(&str, usize, usize)]) -> Vec<(String, usize, usize)> {
        let expected = expected.iter();
        expected.map(|e| (e.0.to_string(), e.1, e.2)).collect()
    }

    #[test]
    fn a_kotlin_function_without_a_body_does_not_take_the_next_one() {
        let src = "interface Users {
    fun find(id: Int): User?
}

class Stored : Users {
    override fun find(id: Int): User? {
        return null
    }

    fun list(
        name: String = \"a\",
        limit: Int = 10
    ): List<User> {
        val all = load()

        return all
    }

    fun next(a: Int) =
        a + 1
}

fun interface Check {
    fun ok(): Boolean
}
";
        let expected = lines(&[("find", 6, 8), ("list", 10, 17), ("next", 19, 20)]);
        assert_eq!(found(&KotlinAnalyzer, src), expected);
    }

    #[test]
    fn a_swift_function_without_a_body_does_not_take_the_next_one() {
        let src = "protocol Shape {
    init(side: Double)
    func area() -> Double
}

struct Square: Shape {
    init(side: Double) {
        self.side = side
    }
    func area() -> Double {
        return side * side
    }
    func same<A, B>(_ a: A, _ b: B) -> Bool
    where A == B {
        return a == b
    }
}
";
        let expected = lines(&[("init", 7, 9), ("area", 10, 12), ("same", 13, 16)]);
        assert_eq!(found(&SwiftAnalyzer, src), expected);
    }
}
