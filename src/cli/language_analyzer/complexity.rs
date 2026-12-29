#![cfg_attr(coverage_nightly, coverage(off))]
//! Shared complexity calculation logic: BraceState, brace-balanced end finding,
//! and the generic ComplexityVisitor used by multiple language analyzers.

use super::types::FunctionInfo;
use crate::services::complexity::ComplexityMetrics;

/// State machine for string-aware brace counting.
/// Handles string literals, char literals, line/block comments, and Rust raw strings.
pub(crate) struct BraceState {
    brace_count: i32,
    found_first_brace: bool,
    in_string: bool,
    in_block_comment: bool,
    in_raw_string: bool,
    raw_hashes: usize,
    escape_next: bool,
}

impl BraceState {
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub(crate) fn new() -> Self {
        Self {
            brace_count: 0,
            found_first_brace: false,
            in_string: false,
            in_block_comment: false,
            in_raw_string: false,
            raw_hashes: 0,
            escape_next: false,
        }
    }

    /// Process one line of source. Returns true when braces reach balance.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub(crate) fn process_line(&mut self, chars: &[char], handle_raw_strings: bool) -> bool {
        let len = chars.len();
        let mut j = 0;
        while j < len {
            if self.escape_next {
                self.escape_next = false;
                j += 1;
                continue;
            }
            if self.in_block_comment || self.in_string || self.in_raw_string {
                j = self.advance_literal(chars, j);
                continue;
            }
            j = self.advance_normal(chars, j, handle_raw_strings);
            if self.found_first_brace && self.brace_count == 0 {
                return true;
            }
        }
        false
    }

    /// Advance through one character inside a literal (string, raw string, block comment).
    fn advance_literal(&mut self, chars: &[char], j: usize) -> usize {
        let len = chars.len();
        let ch = chars[j];
        if self.in_block_comment {
            if ch == '*' && j + 1 < len && chars[j + 1] == '/' {
                self.in_block_comment = false;
                return j + 2;
            }
            return j + 1;
        }
        if self.in_string {
            if ch == '\\' {
                self.escape_next = true;
            } else if ch == '"' {
                self.in_string = false;
            }
            return j + 1;
        }
        // in_raw_string
        if ch == '"' {
            let h = chars[j + 1..].iter().take_while(|&&c| c == '#').count();
            if h >= self.raw_hashes {
                self.in_raw_string = false;
                return j + 1 + self.raw_hashes;
            }
        }
        j + 1
    }

    /// The end of the comment, character or raw string that begins at `j`.
    fn skip(&mut self, chars: &[char], j: usize, handle_raw_strings: bool) -> Option<usize> {
        let at = |i: usize| chars.get(j + i).copied();
        match (chars[j], at(1)) {
            ('/', Some('/')) => Some(chars.len()),
            ('/', Some('*')) => {
                self.in_block_comment = true;
                Some(j + 2)
            }
            // `'x'` or `'\x'`
            ('\'', Some('\\')) if at(3) == Some('\'') => Some(j + 4),
            ('\'', _) if at(2) == Some('\'') => Some(j + 3),
            ('r', _) if handle_raw_strings => self.open_raw_string(chars, j),
            _ => None,
        }
    }

    /// `r"` or `r#"` at `j`: the place after it.
    fn open_raw_string(&mut self, chars: &[char], j: usize) -> Option<usize> {
        let hashes = chars[j + 1..].iter().take_while(|c| **c == '#').count();
        let quote = j + 1 + hashes;
        if chars.get(quote) != Some(&'"') {
            return None;
        }
        self.in_raw_string = true;
        self.raw_hashes = hashes;
        Some(quote + 1)
    }

    /// Process one character in normal state. Returns next position.
    fn advance_normal(&mut self, chars: &[char], j: usize, handle_raw_strings: bool) -> usize {
        if let Some(next) = self.skip(chars, j, handle_raw_strings) {
            return next;
        }
        let ch = chars[j];
        // Regular string
        if ch == '"' {
            self.in_string = true;
            return j + 1;
        }
        // Braces
        if ch == '{' {
            self.brace_count += 1;
            self.found_first_brace = true;
        } else if ch == '}' {
            self.brace_count -= 1;
        }
        j + 1
    }
}

/// String-aware brace counting for C-like languages.
/// Prevents false positive complexity violations from `{` inside string literals.
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub(crate) fn find_brace_balanced_end(
    lines: &[&str],
    start: usize,
    handle_raw_strings: bool,
) -> usize {
    let mut state = BraceState::new();
    for (i, line) in lines.iter().enumerate().skip(start) {
        let chars: Vec<char> = line.chars().collect();
        if state.process_line(&chars, handle_raw_strings) {
            return i;
        }
    }
    lines.len() - 1
}

/// Complexity visitor for analyzing code metrics
pub(crate) struct ComplexityVisitor {
    cyclomatic: u16,
    cognitive: u16,
    /// Open `{` blocks.
    braces: u8,
    /// The indentation of each open block that began with a `:` at the end of a line.
    indented: Vec<usize>,
    max_nesting: u8,
    lines: u16,
    /// 1 if the first block is the body of a function, 0 for code outside of one.
    body: u8,
}

/// The words of a line and what follows each, without names after a dot: `a.catch(b)` is a call.
fn words(code: &str) -> impl Iterator<Item = (&str, &str)> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let mut before = ' ';
    let mut rest = code;
    std::iter::from_fn(move || loop {
        let first = rest.chars().next()?;
        let end = rest.find(|c| is_word(c) != is_word(first));
        let (run, after) = rest.split_at(end.unwrap_or(rest.len()));
        rest = after;
        if is_word(first) && before != '.' {
            return Some((run, after));
        }
        before = run.chars().next_back().unwrap_or(' ');
    })
}

/// The words that are a branch, and cost more the deeper they are.
const BRANCHES: [&str; 7] = ["if", "while", "for", "foreach", "match", "except", "catch"];

/// The logical operator at this place of a line.
fn operator_at(code: &str, at: usize) -> Option<&'static str> {
    const OPERATORS: [&str; 3] = ["&&", "||", "??"];
    let rest = code.get(at..)?;
    let found = OPERATORS.into_iter().find(|o| rest.starts_with(o))?;
    // `|| 1` without a left side is a closure.
    (found != "||" || !opens_a_closure(&code[..at])).then_some(found)
}

/// Is `||` after this text a closure without arguments, as in `map(|| 1)` and `let f = || 1`?
fn opens_a_closure(before: &str) -> bool {
    let before = before.trim_end();
    before.ends_with(['(', ',', '{']) || before.ends_with(" =")
}

/// Is this what follows the keyword in `match value {`?
fn opens_a_match(after: &str) -> bool {
    let value = after.trim_start().chars().next();
    let is_value = value.is_some_and(|c| c.is_alphanumeric() || "_($&*[\"'".contains(c));
    is_value && after.ends_with(['{', ':'])
}

impl ComplexityVisitor {
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub(crate) fn new() -> Self {
        Self {
            cyclomatic: 1, // Base complexity
            cognitive: 0,
            braces: 0,
            indented: Vec::new(),
            max_nesting: 0,
            lines: 0,
            body: 1,
        }
    }

    /// For code outside of functions.
    pub(crate) fn outside() -> Self {
        Self {
            body: 0,
            ..Self::new()
        }
    }

    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub(crate) fn analyze_lines(&mut self, lines: &[&str]) {
        self.lines = lines.len() as u16;

        for line in lines {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            // A line that is not deeper than the one with the `:` is outside of its block.
            let indent = line.len() - line.trim_start().len();
            while self.indented.last().is_some_and(|open| indent <= *open) {
                self.indented.pop();
            }

            self.count_branches(trimmed);

            // Track nesting
            if trimmed.ends_with('{') {
                self.braces = self.braces.saturating_add(1);
            } else if trimmed.ends_with(':') {
                self.indented.push(indent);
            }
            self.max_nesting = self.max_nesting.max(self.nesting());
            if trimmed.starts_with('}') {
                self.braces = self.braces.saturating_sub(1);
            }
        }
    }

    /// Count the branches of a line: its words and its logical operators.
    fn count_branches(&mut self, trimmed: &str) {
        const COMMENTS: [&str; 4] = ["//", "/*", "*", "#"];
        if COMMENTS.iter().any(|start| trimmed.starts_with(start)) {
            return;
        }
        let code = trimmed.split(" //").next().unwrap_or_default();
        let mut after_else = false;
        for (word, after) in words(code) {
            // `match` is a name like any other in Java, C# and Go: `if (match || a) {`.
            let is_name = word == "match" && !opens_a_match(after);
            if word == "if" && after_else {
                self.cyclomatic += 1;
            } else if BRANCHES.contains(&word) && !is_name {
                self.cyclomatic += 1;
                self.cognitive += 1 + self.depth();
            } else {
                self.count_flat(word);
            }
            after_else = word == "else";
        }
        self.count_operators(code);
        self.count_ternaries(code);
    }

    /// The words whose cost in one of the scores does not depend on the nesting.
    fn count_flat(&mut self, word: &str) {
        match word {
            "switch" => self.cognitive += 1 + self.depth(),
            "case" => self.cyclomatic += 1,
            "else" => self.cognitive += 1,
            "elif" | "elsif" | "elseif" => {
                self.cyclomatic += 1;
                self.cognitive += 1;
            }
            _ => {}
        }
    }

    /// `&&`, `||` and `??`. A row of the same operator costs 1 in the cognitive score.
    fn count_operators(&mut self, code: &str) {
        let mut last = "";
        for operator in (0..code.len()).filter_map(|at| operator_at(code, at)) {
            self.cyclomatic += 1;
            self.cognitive += u16::from(operator != last);
            last = operator;
        }
    }

    /// `a ? b : c`, and not `List<? super A>`.
    fn count_ternaries(&mut self, code: &str) {
        let marks = |text: &str| code.matches(text).count();
        let bounds = marks(" ? extends ") + marks(" ? super ");
        for _ in bounds..marks(" ? ") {
            self.cyclomatic += 1;
            self.cognitive += 1 + self.depth();
        }
    }

    /// Open blocks.
    fn nesting(&self) -> u8 {
        let indented = u8::try_from(self.indented.len()).unwrap_or(u8::MAX);
        self.braces.saturating_add(indented)
    }

    /// Open blocks below the function: its own body is not nested in anything.
    fn depth(&self) -> u16 {
        u16::from(self.nesting().saturating_sub(self.body))
    }

    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub(crate) fn into_metrics(self) -> ComplexityMetrics {
        ComplexityMetrics {
            cyclomatic: self.cyclomatic.min(255),
            cognitive: self.cognitive.min(255),
            nesting_max: self.max_nesting.saturating_sub(self.body),
            lines: self.lines,
            halstead: None,
        }
    }
}

/// The complexity of a function, read from its lines.
pub(super) fn complexity_of_lines(content: &str, function: &FunctionInfo) -> ComplexityMetrics {
    let lines: Vec<&str> = content.lines().collect();
    let mut visitor = ComplexityVisitor::new();
    visitor.analyze_lines(&lines[function.line_start..=function.line_end]);
    visitor.into_metrics()
}

/// Finds functions by their first lines, without a syntax tree.
pub(super) trait ByLine {
    fn is_function_declaration(&self, line: &str) -> bool;
    fn extract_function_name(&self, line: &str) -> Option<String>;
    fn find_function_end(&self, lines: &[&str], start: usize) -> usize;

    fn functions_by_line(&self, content: &str) -> Vec<FunctionInfo> {
        let lines: Vec<&str> = content.lines().collect();
        let trimmed = lines.iter().map(|line| line.trim()).enumerate();
        let opening = trimmed.filter(|(_, line)| self.is_function_declaration(line));
        let named = opening.filter_map(|(at, line)| Some((at, self.extract_function_name(line)?)));
        named
            .map(|(line_start, name)| FunctionInfo {
                name,
                line_start,
                line_end: self.find_function_end(&lines, line_start),
            })
            .collect()
    }
}

#[cfg(test)]
mod nesting_tests {
    use super::ComplexityVisitor;

    fn cognitive(text: &str) -> u16 {
        let mut visitor = ComplexityVisitor::new();
        visitor.analyze_lines(&text.lines().collect::<Vec<_>>());
        visitor.into_metrics().cognitive
    }

    /// GH-2722: six `if` in a row were 27 in Python and 12 in JavaScript.
    /// GH-2825: an `if` that is nested in nothing costs 1, so they are 6.
    #[test]
    fn python_and_javascript_nest_alike() {
        let python = |body: &str| format!("def f(a):\n{body}    return a\n");
        let script = |body: &str| format!("function f(a) {{\n{body}  return a;\n}}\n");
        let py_row = "    if a:\n        a += 1\n".repeat(6);
        let js_row = "  if (a) {\n    a += 1;\n  }\n".repeat(6);
        assert_eq!(cognitive(&script(&js_row)), 6);
        assert_eq!(cognitive(&python(&py_row)), 6);

        let py_deep = "    if a:\n        while a:\n            if a:\n                a -= 1\n";
        let js_deep =
            "  if (a) {\n    while (a) {\n      if (a) {\n        a -= 1;\n      }\n    }\n  }\n";
        assert_eq!(cognitive(&script(js_deep)), 1 + 2 + 3);
        assert_eq!(cognitive(&python(py_deep)), 1 + 2 + 3);
    }

    /// An empty line closed a block in every language.
    #[test]
    fn an_empty_line_changes_nothing() {
        for text in [
            "def f(a):\n    if a:\n        while a:\n            a -= 1\n    return a\n",
            "function f(a) {\n  if (a) {\n    while (a) {\n      a -= 1;\n    }\n  }\n}\n",
        ] {
            assert_eq!(cognitive(&text.replace('\n', "\n\n")), cognitive(text));
        }
    }

    #[test]
    fn a_case_ends_where_the_next_one_begins() {
        let case = "    case 1:\n      go();\n      break;\n";
        let switch = |n| {
            let text = format!(
                "function f(a) {{\n  switch (a) {{\n{}  }}\n}}\n",
                case.repeat(n)
            );
            cognitive(&text)
        };
        assert_eq!(switch(3) - switch(2), switch(2) - switch(1));
    }
}
