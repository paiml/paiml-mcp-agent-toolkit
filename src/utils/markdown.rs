//! Which parts of a Markdown file are code (GH-2739).

use std::ops::Range;

/// Knows for each line, from the first one on, whether it is in a fenced code block.
#[derive(Debug, Default)]
pub struct CodeBlocks {
    /// The character and the length of the fence that opened the block
    open: Option<(char, usize)>,
}

impl CodeBlocks {
    /// True for a line of a code block, the fences included.
    ///
    /// Only a fence of the same character that is at least as long ends a block. A shorter
    /// one is part of the example.
    pub fn contains(&mut self, line: &str) -> bool {
        let text = line.trim_start_matches([' ', '\t', '>']);
        let text = match self.open {
            None => after_list_marker(text),
            Some(_) => text,
        };
        let mark = text.chars().next().filter(|c| matches!(c, '`' | '~'));
        let length = text.chars().take_while(|c| Some(*c) == mark).count();
        let rest = text[length..].trim();
        match (self.open, mark) {
            (Some((open, least)), _) => {
                if mark == Some(open) && length >= least && rest.is_empty() {
                    self.open = None;
                }
                true
            }
            (None, Some(mark)) if length >= 3 && !(mark == '`' && rest.contains('`')) => {
                self.open = Some((mark, length));
                true
            }
            _ => false,
        }
    }
}

/// The text of a list item: a code block can begin right behind its marker.
fn after_list_marker(text: &str) -> &str {
    let digits = text.trim_start_matches(|c: char| c.is_ascii_digit());
    let ordered = digits.len() < text.len();
    let marker: &[char] = if ordered {
        &['.', ')']
    } else {
        &['-', '*', '+']
    };
    match digits.strip_prefix(marker) {
        Some(item) if item.starts_with(' ') => item.trim_start(),
        _ => text,
    }
}

/// The parts of a line between backticks: a run of them ends at the next one of its length.
#[must_use]
pub fn inline_code(line: &str) -> Vec<Range<usize>> {
    let run = |from: usize| line[from..].bytes().take_while(|b| *b == b'`').count();
    let next = |from: usize| line[from..].find('`').map(|at| (from + at, run(from + at)));
    let (mut spans, mut from) = (Vec::new(), 0);
    while let Some((start, length)) = next(from) {
        from = start + length;
        let mut ends = std::iter::successors(next(from), |(at, n)| next(at + n));
        if let Some((end, _)) = ends.find(|(_, n)| *n == length) {
            from = end + length;
            spans.push(start..from);
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers of the lines that are not code, counted from 1.
    fn prose(text: &str) -> Vec<usize> {
        let mut code = CodeBlocks::default();
        let lines = text.lines().enumerate();
        lines
            .filter(|(_, line)| !code.contains(line))
            .map(|(i, _)| i + 1)
            .collect()
    }

    #[test]
    fn a_block_ends_with_a_fence_of_its_kind_and_length() {
        assert_eq!(prose("a\n```rust\nb\n```\nc"), [1, 5]);
        assert_eq!(prose("````md\n```\na\n```\nb\n````\nc"), [7]);
        assert_eq!(prose("~~~\n```\na\n~~~\nb"), [5]);
        assert_eq!(
            prose("```\n```rust\na\n```\nb"),
            [5],
            "a fence with a name ends nothing"
        );
        assert_eq!(prose("- ```\n  a\n  ```\n- b"), [4], "a block in a list");
        assert_eq!(
            prose("1. ```\n   a\n   ```\nb\n> ```\n> c\n> ```\nd"),
            [4, 8]
        );
        assert_eq!(prose("```a``` is inline\nb"), [1, 2]);
    }

    #[test]
    fn inline_code_ends_with_as_many_backticks() {
        let code = |line: &'static str| -> Vec<&str> {
            inline_code(line)
                .into_iter()
                .map(|span| &line[span])
                .collect()
        };
        assert_eq!(code("a `b` c"), ["`b`"]);
        assert_eq!(code("``a ` b`` `c`"), ["``a ` b``", "`c`"]);
        assert!(code("`` a ` b").is_empty());
        assert!(code("no code").is_empty());
    }
}
