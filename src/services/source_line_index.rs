//! Measured line spans for Rust function definitions, derived from source text.
//!
//! This exists because two production paths used to *invent* function extents
//! instead of measuring them:
//!
//! * `ast_rust_compat` gave the last function in every file
//!   `line_end = line_start + 50` and `metrics.lines = 50` — a constant dressed
//!   up as a measurement, frequently past EOF (#652, #656).
//! * `unified_rust_analyzer` (the analyzer behind `pmat context`) emitted
//!   `line_start: 0`, `line_end: 0` and a hard-coded `lines: 10` (#686).
//!
//! Every span here is read off the source text; when a definition cannot be
//! located the span is [`LineSpan::UNKNOWN`] (zeroes) rather than a plausible
//! guess, so callers can tell "not measured" from "measured as N".

use std::collections::{HashMap, VecDeque};

use super::rust_code_only::{closing_bracket, code_only, is_name_byte, next_visible};

/// A 1-based, inclusive line span in a source file.
///
/// `start == 0` means the definition could not be located in the source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LineSpan {
    pub start: u32,
    pub end: u32,
}

impl LineSpan {
    /// Sentinel for "this definition was not located in the source text".
    pub const UNKNOWN: Self = Self { start: 0, end: 0 };

    /// Number of source lines the definition covers, or 0 when unknown.
    #[must_use]
    pub fn line_count(&self) -> u32 {
        if self.start == 0 || self.end < self.start {
            0
        } else {
            self.end - self.start + 1
        }
    }
}

/// Index of the functions with a body in one Rust source file, in textual order.
///
/// These are the functions that `syn` finds: what a comment, a string or the arguments of a macro
/// say is none (GH-2712).
#[derive(Debug, Clone, Default)]
pub struct FunctionSpans {
    by_name: HashMap<String, VecDeque<Entry>>,
    total_lines: u32,
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    span: LineSpan,
    /// Inside of the body of another function.
    nested: bool,
}

impl FunctionSpans {
    /// Record the span of every function with a body in `content`.
    ///
    /// Duplicate names (an impl method and a free function, or the same method
    /// name in two impl blocks) are kept as a queue in textual order so callers
    /// walking the AST in source order get the right one.
    #[must_use]
    pub fn from_source(content: &str) -> Self {
        let code = code_only(content);
        let mut by_name: HashMap<String, VecDeque<Entry>> = HashMap::new();
        let (mut at, mut line, mut counted, mut outer_end) = (0, 1, 0, 0);
        while let Some(function) = next_function(&code, at) {
            at = function.name_end;
            line += newlines(&code[counted..function.keyword]);
            counted = function.keyword;
            let Some(open) = body(&code, function.name_end) else {
                continue; // The declaration in a trait has no body (GH-2747).
            };
            let close = closing_bracket(&code, open);
            let span = LineSpan {
                start: line,
                end: line + newlines(&code[function.keyword..=close]),
            };
            let nested = function.keyword < outer_end;
            outer_end = outer_end.max(close);
            let entries = by_name.entry(function.name).or_default();
            entries.push_back(Entry { span, nested });
        }
        Self {
            by_name,
            total_lines: content.lines().count() as u32,
        }
    }

    /// The spans of `names`, which are all functions of the file outside of others, in textual order.
    ///
    /// A name that the text has more or less often gets no span rather than that of another function.
    #[must_use]
    pub fn outside_of_functions(mut self, names: &[&str]) -> Vec<LineSpan> {
        let mut wanted: HashMap<&str, usize> = HashMap::new();
        for name in names {
            *wanted.entry(name).or_default() += 1;
        }
        self.by_name.retain(|name, entries| {
            entries.retain(|entry| !entry.nested);
            wanted.get(name.as_str()) == Some(&entries.len())
        });
        let spans = names.iter().map(|name| self.take(name));
        spans.map(Option::unwrap_or_default).collect()
    }

    /// Real number of lines in the file (what `total_complexity.lines` must report).
    #[must_use]
    pub fn total_lines(&self) -> u32 {
        self.total_lines
    }

    /// Consume and return the next span recorded for `name`, in textual order.
    pub fn take(&mut self, name: &str) -> Option<LineSpan> {
        let entry = self.by_name.get_mut(name)?.pop_front()?;
        Some(entry.span)
    }
}

/// A `fn name`: the positions of the `fn` and behind the name.
struct Function {
    keyword: usize,
    name: String,
    name_end: usize,
}

/// The next `fn name` from `from` on. The type `fn(u8)` has no name.
fn next_function(code: &[u8], from: usize) -> Option<Function> {
    let mut at = from;
    loop {
        let keyword = at + code[at..].windows(2).position(|word| word == b"fn")?;
        at = keyword + 2;
        let begin = next_visible(code, at);
        let is_word = keyword == 0 || !is_name_byte(code[keyword - 1]);
        if !is_word || begin == at {
            continue;
        }
        // `fn r#type()`: `syn` calls it `r#type`, too.
        let raw = if code[begin..].starts_with(b"r#") {
            2
        } else {
            0
        };
        let name = code[begin + raw..].iter().take_while(|b| is_name_byte(**b));
        let name_end = begin + raw + name.count();
        if name_end > begin + raw {
            return Some(Function {
                keyword,
                name: String::from_utf8_lossy(&code[begin..name_end]).into_owned(),
                name_end,
            });
        }
    }
}

/// The `{` of the body: it comes before a `;`, not counting those inside of brackets, as in
/// `fn f(key: [u8; 4]) -> Id<{ 4 }> {`.
fn body(code: &[u8], from: usize) -> Option<usize> {
    let mut at = from;
    loop {
        match code.get(at)? {
            b'(' | b'[' => at = closing_bracket(code, at),
            b'{' if code[from..at].trim_ascii_end().ends_with(b"<") => {
                at = closing_bracket(code, at)
            }
            b'{' => return Some(at),
            b';' | b'}' => return None,
            _ => {}
        }
        at += 1;
    }
}

fn newlines(code: &[u8]) -> u32 {
    code.iter().filter(|byte| **byte == b'\n').count() as u32
}

#[cfg(test)]
impl LineSpan {
    /// True when the span was actually measured.
    #[must_use]
    pub fn is_known(&self) -> bool {
        self.start > 0
    }
}

#[cfg(test)]
impl FunctionSpans {
    /// Look at the first remaining span for `name` without consuming it.
    #[must_use]
    pub fn peek(&self, name: &str) -> Option<LineSpan> {
        Some(self.by_name.get(name)?.front()?.span)
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_are_real_extents_not_padded_guesses() {
        // #656: the last function used to get line_start + 50, past EOF.
        let src = "fn only_one() -> i32 { 42 }\n";
        let spans = FunctionSpans::from_source(src);
        assert_eq!(spans.total_lines(), 1);
        assert_eq!(spans.peek("only_one"), Some(LineSpan { start: 1, end: 1 }));
    }

    #[test]
    fn last_function_ends_at_its_closing_brace() {
        // #652 fixture: cc_six 1-9, cc_one 11-13, file 13 lines.
        let src = concat!(
            "pub fn cc_six(a: i32) -> i32 {\n",
            "    let mut t = 0;\n",
            "    if a > 1 { t += 1; }\n",
            "    if a > 2 { t += 1; }\n",
            "    if a > 3 { t += 1; }\n",
            "    if a > 4 { t += 1; }\n",
            "    if a > 5 { t += 1; }\n",
            "    t\n",
            "}\n",
            "\n",
            "pub fn cc_one(a: i32) -> i32 {\n",
            "    a + 1\n",
            "}\n",
        );
        let spans = FunctionSpans::from_source(src);
        assert_eq!(spans.total_lines(), 13);
        assert_eq!(spans.peek("cc_six"), Some(LineSpan { start: 1, end: 9 }));
        assert_eq!(spans.peek("cc_one"), Some(LineSpan { start: 11, end: 13 }));
    }

    #[test]
    fn duplicate_names_are_returned_in_textual_order() {
        let src = "impl A {\n    fn go(&self) {}\n}\nfn go() {\n    ()\n}\n";
        let mut spans = FunctionSpans::from_source(src);
        assert_eq!(spans.take("go"), Some(LineSpan { start: 2, end: 2 }));
        assert_eq!(spans.take("go"), Some(LineSpan { start: 4, end: 6 }));
        assert_eq!(spans.take("go"), None);
    }

    #[test]
    fn bodyless_trait_method_does_not_swallow_the_file() {
        let src = "trait T {\n    fn required(&self) -> u8;\n}\n\nfn after() {}\n";
        let spans = FunctionSpans::from_source(src);
        assert_eq!(spans.peek("required"), None);
        assert_eq!(spans.peek("after"), Some(LineSpan { start: 5, end: 5 }));
    }

    /// GH-2747: `go` of `A` had line 2, and a function with a `;` in its signature ended there.
    #[test]
    fn a_method_has_its_own_line_and_not_that_of_the_trait() {
        let src = "trait T {\n    fn go(\n        &self,\n    );\n}\nimpl T for A {\n    \
                   fn go(&self) {}\n}\nfn f(key: [u8; 4]) {\n    ()\n}\n";
        let spans = FunctionSpans::from_source(src);
        assert_eq!(spans.peek("go"), Some(LineSpan { start: 7, end: 7 }));
        assert_eq!(spans.peek("f"), Some(LineSpan { start: 9, end: 11 }));
        let spans = FunctionSpans::from_source("trait T { fn go(); }\nimpl T for A { fn go() {} }");
        assert_eq!(spans.peek("go"), Some(LineSpan { start: 2, end: 2 }));
    }

    /// GH-2712: each of these moved the lines of all later functions of that name.
    #[test]
    fn only_what_the_parser_sees_has_a_place_in_the_queue() {
        let before = [
            "trait T { fn go(&self); }",
            "trait T {\n    fn go(\n        &self,\n    ) -> u8;\n}",
            "make! { fn go() {} }",
            "macro_rules! make { () => { fn go() {} } }",
            "const S: &str = \"\nfn go() {}\n\";",
            "const S: &str = r#\"\nfn go() { \"{\" }\n\"#;",
            "/* fn go() {} */",
            "type F = fn(u8) -> u8;",
        ];
        for text in before {
            let source = format!("{text}\nfn go() {{\n}}\n");
            let start = text.lines().count() as u32 + 1;
            let mut spans = FunctionSpans::from_source(&source);
            let expected = LineSpan {
                start,
                end: start + 1,
            };
            assert_eq!(spans.take("go"), Some(expected), "{source}");
            assert_eq!(spans.take("go"), None, "{source}");
        }
    }

    #[test]
    fn a_function_inside_of_another_is_left_out_on_request() {
        let source = "fn a() {\n    fn go() {}\n    impl A { fn go() {} }\n}\nfn go() {}\n";
        let spans = FunctionSpans::from_source(source);
        assert_eq!(spans.peek("go"), Some(LineSpan { start: 2, end: 2 }));
        let outer = spans.clone().outside_of_functions(&["a", "go"]);
        assert_eq!(
            outer,
            [LineSpan { start: 1, end: 4 }, LineSpan { start: 5, end: 5 }]
        );
        let one_too_many = spans.outside_of_functions(&["a", "go", "go"]);
        assert_eq!(one_too_many[1..], [LineSpan::UNKNOWN; 2]);
    }

    #[test]
    fn two_functions_in_a_line_and_a_name_on_the_next() {
        let mut spans = FunctionSpans::from_source(
            "fn a() {} fn a() -> Id<{ 4 }> {\n}\nfn\nb() {}\nfn r#type() {}",
        );
        assert_eq!(spans.take("a"), Some(LineSpan { start: 1, end: 1 }));
        assert_eq!(spans.take("a"), Some(LineSpan { start: 1, end: 2 }));
        assert_eq!(spans.take("b"), Some(LineSpan { start: 3, end: 4 }));
        assert_eq!(spans.take("r#type"), Some(LineSpan { start: 5, end: 5 }));
    }

    #[test]
    fn doc_comments_are_not_functions() {
        // #655: `/// fn 2: ...` used to be parsed as a function named "2".
        let src = "/// fn 2: helper\n/// fn 3: other\nfn real() {}\n";
        let spans = FunctionSpans::from_source(src);
        assert_eq!(spans.peek("2"), None);
        assert_eq!(spans.peek("3"), None);
        assert_eq!(spans.peek("real"), Some(LineSpan { start: 3, end: 3 }));
    }

    #[test]
    fn unknown_span_reports_zero_lines_not_one() {
        assert_eq!(LineSpan::UNKNOWN.line_count(), 0);
        assert!(!LineSpan::UNKNOWN.is_known());
        assert!(LineSpan { start: 4, end: 4 }.is_known());
        assert_eq!(LineSpan { start: 4, end: 4 }.line_count(), 1);
    }

    #[test]
    fn empty_source_yields_empty_index() {
        let spans = FunctionSpans::from_source("");
        assert_eq!(spans.total_lines(), 0);
        assert_eq!(spans.peek("anything"), None);
    }
}
