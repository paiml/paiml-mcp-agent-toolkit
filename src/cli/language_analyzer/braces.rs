//! The functions of Go, which a normal build has no parser for (GH-2756).
//!
//! The code is read as blocks: the text before a `{` says whether the block is
//! a function. Line breaks play no role, so every layout is read alike.

use super::complexity::ComplexityVisitor;
use super::types::{FunctionInfo, LanguageAnalyzer};
use crate::cli::analysis::symbol_table::{mask_non_code, CommentSyntax};
use crate::services::complexity::ComplexityMetrics;

/// Reads the blocks of Go code.
pub struct BraceAnalyzer;

struct Block {
    /// The index of the function whose body this is.
    function: Option<usize>,
    /// How many `(` and `[` were open before the block.
    parens: usize,
    /// Where the statement around it began, if it goes on after the `}`.
    statement: Option<usize>,
}

fn is_name(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The length of the group in brackets at the start of `text`.
fn group(text: &str) -> usize {
    let mut depth = 0;
    for (at, byte) in text.bytes().enumerate() {
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' if depth <= 1 => return at + 1,
            b')' | b']' | b'}' => depth -= 1,
            _ => {}
        }
    }
    text.len()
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

/// Reads the code from start to end and collects its functions.
struct Reader<'a> {
    code: &'a str,
    /// Where the statement began that is being read.
    statement: usize,
    parens: usize,
    line: usize,
    blocks: Vec<Block>,
    functions: Vec<FunctionInfo>,
}

impl<'a> Reader<'a> {
    fn header(&self, at: usize) -> &'a str {
        self.code[self.statement..at].trim_start()
    }

    fn add(&mut self, name: String, header: &str) {
        self.functions.push(FunctionInfo {
            name,
            line_start: self.line - header.matches('\n').count(),
            line_end: self.line,
        });
    }

    fn open(&mut self, at: usize) {
        let header = self.header(at);
        let words = header.trim_end();
        let is_type = words.ends_with("interface") || words.ends_with("struct");
        let goes_on = self.parens > 0 || is_type;
        let name = if goes_on { None } else { go_function(header) };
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
        let code = mask_non_code(content, CommentSyntax::Go);
        let code = String::from_utf8_lossy(&code);
        let mut reader = Reader {
            code: &code,
            statement: 0,
            parens: 0,
            line: 0,
            blocks: Vec::new(),
            functions: Vec::new(),
        };
        for (at, byte) in code.bytes().enumerate() {
            match byte {
                b'\n' => reader.line += 1,
                b'(' | b'[' => reader.parens += 1,
                b')' | b']' => reader.parens = reader.parens.saturating_sub(1),
                b'{' => reader.open(at),
                b'}' => reader.close(at),
                _ => {}
            }
            if byte == b'\n' && reader.parens == 0 {
                reader.statement = at + 1;
            }
        }
        reader.functions
    }

    fn estimate_complexity(&self, content: &str, function: &FunctionInfo) -> ComplexityMetrics {
        let lines: Vec<&str> = content.lines().collect();
        let mut visitor = ComplexityVisitor::new();
        visitor.analyze_lines(&lines[function.line_start..=function.line_end]);
        visitor.into_metrics()
    }
}

#[cfg(test)]
#[path = "braces_tests.rs"]
mod tests;
