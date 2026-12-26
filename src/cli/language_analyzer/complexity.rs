#![cfg_attr(coverage_nightly, coverage(off))]
//! Shared complexity calculation logic: BraceState, brace-balanced end finding,
//! and the generic ComplexityVisitor used by multiple language analyzers.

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

    /// Process one character in normal state. Returns next position.
    fn advance_normal(&mut self, chars: &[char], j: usize, handle_raw_strings: bool) -> usize {
        let len = chars.len();
        let ch = chars[j];
        // Line comment: skip to end
        if ch == '/' && j + 1 < len && chars[j + 1] == '/' {
            return len;
        }
        // Block comment
        if ch == '/' && j + 1 < len && chars[j + 1] == '*' {
            self.in_block_comment = true;
            return j + 2;
        }
        // Char literal: 'x' or '\x'
        if ch == '\'' && j + 2 < len {
            if chars[j + 1] == '\\' && j + 3 < len && chars[j + 3] == '\'' {
                return j + 4;
            }
            if chars[j + 2] == '\'' {
                return j + 3;
            }
        }
        // Raw string
        if handle_raw_strings && ch == 'r' {
            let h = chars[j + 1..].iter().take_while(|&&c| c == '#').count();
            let qp = j + 1 + h;
            if qp < len && chars[qp] == '"' {
                self.in_raw_string = true;
                self.raw_hashes = h;
                return qp + 1;
            }
        }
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

    /// Count the control flow keywords of a line.
    fn count_branches(&mut self, trimmed: &str) {
        if self.is_control_flow(trimmed) {
            self.cyclomatic += 1;
            self.cognitive += 1 + u16::from(self.nesting());
        }

        if trimmed.contains("else") {
            self.cyclomatic += 1;
            self.cognitive += 1;
        }
    }

    fn nesting(&self) -> u8 {
        let indented = u8::try_from(self.indented.len()).unwrap_or(u8::MAX);
        self.braces.saturating_add(indented)
    }

    fn is_control_flow(&self, line: &str) -> bool {
        line.contains("if ")
            || line.contains("while ")
            || line.contains("for ")
            || line.contains("match ")
            || line.contains("switch ")
            || line.contains("case ")
            || line.contains("elif ")
            || line.contains("except ")
            || line.contains("catch ")
    }

    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub(crate) fn into_metrics(self) -> ComplexityMetrics {
        ComplexityMetrics {
            cyclomatic: self.cyclomatic.min(255),
            cognitive: self.cognitive.min(255),
            nesting_max: self.max_nesting,
            lines: self.lines,
            halstead: None,
        }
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
    #[test]
    fn python_and_javascript_nest_alike() {
        let python = |body: &str| format!("def f(a):\n{body}    return a\n");
        let script = |body: &str| format!("function f(a) {{\n{body}  return a;\n}}\n");
        let py_row = "    if a:\n        a += 1\n".repeat(6);
        let js_row = "  if (a) {\n    a += 1;\n  }\n".repeat(6);
        assert_eq!(cognitive(&script(&js_row)), 12);
        assert_eq!(cognitive(&python(&py_row)), 12);

        let py_deep = "    if a:\n        while a:\n            if a:\n                a -= 1\n";
        let js_deep =
            "  if (a) {\n    while (a) {\n      if (a) {\n        a -= 1;\n      }\n    }\n  }\n";
        assert_eq!(cognitive(&script(js_deep)), 2 + 3 + 4);
        assert_eq!(cognitive(&python(py_deep)), 2 + 3 + 4);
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
