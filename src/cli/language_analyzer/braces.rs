//! The functions of Go, Java and C#, which a normal build has no parser for (GH-2756).
//!
//! The code is read as blocks: the text before a `{` says whether the block is
//! a function. Line breaks play no role, so every layout is read alike.

use super::complexity::ComplexityVisitor;
use super::types::{FunctionInfo, LanguageAnalyzer};
use crate::cli::analysis::symbol_table::{mask_non_code, CommentSyntax};
use crate::services::complexity::ComplexityMetrics;

/// Reads Go, Java and C#; C and C++ too in a build without their parser.
pub struct BraceAnalyzer {
    go: bool,
}

struct Block {
    /// The index of the function whose body this is.
    function: Option<usize>,
    /// How many `(` and `[` were open before the block.
    parens: usize,
    /// Where the statement around it began, if it goes on after the `}`.
    statement: Option<usize>,
}

/// Words before a `(` that no function has as its name.
const KEYWORDS: &str = "if for foreach while switch catch using lock fixed when try synchronized \
                        return sizeof typeof else do";
/// Words before the tuple in `public (int, int) Pair(int a)`.
const MODIFIERS: &str = "public private protected internal static async virtual override readonly";
/// Words that make a call or a type of the name after them.
const NOT_BEFORE_A_NAME: &str =
    "new return throw case else await class struct record interface enum";

/// Is `word` one of the words in `list`?
fn is_in(list: &str, word: &str) -> bool {
    list.split_whitespace().any(|entry| entry == word)
}

fn is_name(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The length of the group in brackets at the start of `text`.
fn group(text: &str) -> usize {
    let mut depth = 0;
    let end = text.bytes().position(|byte| {
        let change = match byte {
            b'(' | b'[' | b'{' => 1,
            b')' | b']' | b'}' => -1,
            _ => 0,
        };
        depth += change;
        change < 0 && depth <= 0
    });
    end.map_or(text.len(), |at| at + 1)
}

/// The part of `text` before the `<...>` at its end.
fn without_generics(text: &str) -> &str {
    let mut depth = 0;
    for (at, byte) in text.bytes().enumerate().rev() {
        depth += i32::from(byte == b'>');
        if depth == 0 {
            return text;
        }
        depth -= i32::from(byte == b'<');
        if depth == 0 {
            return text[..at].trim_end();
        }
    }
    text
}

/// Blanks `#define`, `#ifdef`, `#region` and the like: a `do {} while (0)` in a macro
/// has no `;` and would run into the function after it.
fn blank_directives(code: &mut [u8]) {
    let mut goes_on = false;
    for line in code.split_mut(|byte| *byte == b'\n') {
        let directive = goes_on || line.trim_ascii_start().starts_with(b"#");
        goes_on = directive && line.trim_ascii_end().ends_with(b"\\");
        if directive {
            line.fill(b' ');
        }
    }
}

/// The text after `@Name(...)` and `[Name(...)]`.
fn without_attributes(mut text: &str) -> &str {
    loop {
        text = text.trim_start();
        text = if let Some(name) = text.strip_prefix('@') {
            let rest = name.trim_start_matches(|c| is_name(c) || c == '.');
            let arguments = rest.trim_start();
            if arguments.starts_with('(') {
                &arguments[group(arguments)..]
            } else {
                rest
            }
        } else if text.starts_with('[') {
            &text[group(text)..]
        } else {
            return text;
        };
    }
}

/// The name in a header such as `public int Add(int a)`, and what follows the `)`.
fn method(header: &str) -> Option<(String, &str)> {
    let mut from = 0;
    while let Some(open) = header[from..].find('(').map(|at| from + at) {
        let close = open + group(&header[open..]);
        let after = &header[close..];
        let before = header[..open].trim_end();
        if let Some(at) = before.rfind("operator") {
            return Some((before[at..].to_string(), after));
        }
        let before = without_generics(before);
        let name = before.trim_end_matches(is_name).len();
        let (words, name) = before.split_at(name);
        if !name.is_empty() && !is_in(MODIFIERS, name) {
            let word = words.split_whitespace().last().unwrap_or_default();
            let known = is_in(KEYWORDS, name)
                || is_in(NOT_BEFORE_A_NAME, word)
                || after.trim_start().starts_with([',', '.', '?']);
            // a C macro makes the name: `int PREFIX(inflate)(int a)`
            let is_macro = after.trim_start().starts_with('(');
            let name = if is_macro {
                &header[words.len()..close]
            } else {
                name
            };
            return (!known && !words.contains('=')).then(|| (name.to_string(), after));
        }
        from = header.len() - after.len(); // a tuple: `(int, int) Pair(int a)`
    }
    None
}

/// The name in a header such as `func (t *T) Name(a int) error`.
fn go_function(header: &str) -> Option<String> {
    let rest = header.strip_prefix("func")?.trim_start();
    let receiver = if rest.starts_with('(') {
        group(rest)
    } else {
        0
    };
    let rest = rest[receiver..].trim_start();
    let name = &rest[..rest.find(|c| !is_name(c))?];
    let named = !name.is_empty() && rest[name.len()..].starts_with(['(', '[']);
    named.then(|| name.to_string())
}

impl BraceAnalyzer {
    #[must_use]
    pub fn new(go: bool) -> Self {
        Self { go }
    }

    /// The text without comments, strings and directives, every line in its place.
    fn code(&self, content: &str) -> String {
        let syntax = if self.go {
            CommentSyntax::Go
        } else {
            CommentSyntax::CStyle
        };
        let mut code = mask_non_code(content, syntax);
        blank_directives(&mut code);
        String::from_utf8_lossy(&code).into_owned()
    }
}

/// Reads the code from start to end and collects its functions.
struct Reader<'a> {
    code: &'a str,
    go: bool,
    /// Where the statement began that is being read.
    statement: usize,
    parens: usize,
    line: usize,
    blocks: Vec<Block>,
    functions: Vec<FunctionInfo>,
}

impl<'a> Reader<'a> {
    fn read(&mut self, at: usize, byte: u8) {
        match byte {
            b'{' => self.open(at),
            b'}' => self.close(at),
            b';' => self.semicolon(at),
            b'\n' => self.new_line(at),
            _ => self.bracket(byte),
        }
    }

    fn bracket(&mut self, byte: u8) {
        match byte {
            b'(' | b'[' => self.parens += 1,
            b')' | b']' => self.parens = self.parens.saturating_sub(1),
            _ => {}
        }
    }

    /// In Go the end of a line ends a statement, outside of brackets.
    fn new_line(&mut self, at: usize) {
        self.line += 1;
        if self.go && self.parens == 0 {
            self.statement = at + 1;
        }
    }

    fn header(&self, at: usize) -> &'a str {
        without_attributes(&self.code[self.statement..at])
    }

    fn add(&mut self, name: String, header: &str) {
        self.functions.push(FunctionInfo {
            name,
            line_start: self.line - header.matches('\n').count(),
            line_end: self.line,
        });
    }

    /// `int Add(int a) => a + 1;` is a function, too.
    fn semicolon(&mut self, at: usize) {
        if self.parens > 0 {
            return;
        }
        let header = self.header(at);
        if let Some((name, after)) = method(header) {
            if after.trim_start().starts_with("=>") {
                self.add(name, header);
            }
        }
        self.statement = at + 1;
    }

    fn open(&mut self, at: usize) {
        let header = self.header(at);
        let words = header.trim_end();
        let is_type = self.go && (words.ends_with("interface") || words.ends_with("struct"));
        let goes_on = self.parens > 0 || is_type;
        let name = match (goes_on, self.go) {
            (true, _) => None,
            (false, true) => go_function(header),
            (false, false) => method(header).map(|(name, _)| name),
        };
        let function = name.map(|name| {
            self.add(name, header);
            self.functions.len() - 1
        });
        self.blocks.push(Block {
            function,
            parens: self.parens,
            statement: goes_on.then_some(self.statement),
        });
        (self.statement, self.parens) = (at + 1, 0);
    }

    fn close(&mut self, at: usize) {
        self.statement = at + 1;
        let Some(block) = self.blocks.pop() else {
            return;
        };
        self.parens = block.parens;
        self.statement = block.statement.unwrap_or(self.statement);
        if let Some(function) = block.function {
            self.functions[function].line_end = self.line;
        }
    }
}

impl LanguageAnalyzer for BraceAnalyzer {
    fn extract_functions(&self, content: &str) -> Vec<FunctionInfo> {
        let code = self.code(content);
        let mut reader = Reader {
            code: &code,
            go: self.go,
            statement: 0,
            parens: 0,
            line: 0,
            blocks: Vec::new(),
            functions: Vec::new(),
        };
        for (at, byte) in code.bytes().enumerate() {
            reader.read(at, byte);
        }
        reader.functions
    }

    fn estimate_complexity(&self, content: &str, function: &FunctionInfo) -> ComplexityMetrics {
        self.score(content, std::slice::from_ref(function))
            .remove(0)
    }

    fn score(&self, content: &str, functions: &[FunctionInfo]) -> Vec<ComplexityMetrics> {
        let code = self.code(content);
        let lines: Vec<&str> = code.lines().collect();
        let score = |function: &FunctionInfo| {
            let mut visitor = ComplexityVisitor::new();
            visitor.analyze_lines(&lines[function.line_start..=function.line_end]);
            visitor.into_metrics()
        };
        functions.iter().map(score).collect()
    }
}

#[cfg(test)]
#[path = "braces_tests.rs"]
mod tests;
