//! Rust source with everything blanked that is no code to a parser (GH-2712).
//!
//! Comments, strings, characters and the arguments of macros become spaces. What stays is where it
//! was, so a position in the result is a position in the source.

/// `source` with comments, literals and macro arguments as spaces. Lines and byte positions stay.
#[must_use]
pub(super) fn code_only(source: &str) -> Vec<u8> {
    let mut code = without_literals(source.as_bytes());
    blank_macro_arguments(&mut code);
    code
}

/// Is `byte` a part of a name? All of a name in another alphabet is.
pub(super) fn is_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || !byte.is_ascii()
}

fn blank(code: &mut [u8]) {
    for byte in code.iter_mut().filter(|byte| **byte != b'\n') {
        *byte = b' ';
    }
}

fn without_literals(source: &[u8]) -> Vec<u8> {
    let mut code = source.to_vec();
    let mut at = 0;
    while at < source.len() {
        let rest = &source[at..];
        let in_name = at > 0 && is_name_byte(source[at - 1]);
        if let Some(length) = comment(rest).or_else(|| literal(rest, in_name)) {
            let end = source.len().min(at + length);
            blank(&mut code[at..end]);
            at = end;
        } else {
            at += 1;
        }
    }
    code
}

/// The length of the comment at the start of `text`.
fn comment(text: &[u8]) -> Option<usize> {
    if text.starts_with(b"//") {
        return Some(text.iter().position(|b| *b == b'\n').unwrap_or(text.len()));
    }
    text.starts_with(b"/*").then(|| block_comment(text))
}

/// Block comments in Rust can hold others.
fn block_comment(text: &[u8]) -> usize {
    let (mut depth, mut at) = (1, 2);
    while depth > 0 && at < text.len() {
        let (step, length) = match &text[at..] {
            [b'/', b'*', ..] => (1, 2),
            [b'*', b'/', ..] => (-1, 2),
            _ => (0, 1),
        };
        depth += step;
        at += length;
    }
    at
}

/// The length of the string or character at the start of `text`. `in_name`: a name goes on here, so
/// an `r` begins no raw string.
fn literal(text: &[u8], in_name: bool) -> Option<usize> {
    match text.first()? {
        b'"' => Some(closing(text, 1, b'"')),
        b'\'' => character(text),
        b'r' if !in_name => raw_string(text),
        // `br"…"` and `cr"…"`; the quote of `b"…"` and `c"…"` is found on its own.
        b'b' | b'c' if !in_name => raw_string(&text[1..]).map(|length| length + 1),
        _ => None,
    }
}

/// Behind the next `quote` from `from` on that has no `\` before it.
fn closing(text: &[u8], from: usize, quote: u8) -> usize {
    let mut at = from;
    while at < text.len() && text[at] != quote {
        at += if text[at] == b'\\' { 2 } else { 1 };
    }
    text.len().min(at + 1)
}

/// `'a'` and `'\u{1F600}'`, but not the lifetime `'a`.
fn character(text: &[u8]) -> Option<usize> {
    if text.get(1) == Some(&b'\\') {
        return Some(closing(text, 1, b'\''));
    }
    let width = match text.get(1)? {
        0..=0x7f => 1,
        0x80..=0xdf => 2,
        0xe0..=0xef => 3,
        _ => 4,
    };
    (text.get(1 + width) == Some(&b'\'')).then_some(width + 2)
}

/// `r"…"`, `r#"…"#` and so on, but not the name `r#type`.
fn raw_string(text: &[u8]) -> Option<usize> {
    let hashes = text
        .strip_prefix(b"r")?
        .iter()
        .take_while(|b| **b == b'#')
        .count();
    let begin = 1 + hashes;
    if text.get(begin) != Some(&b'"') {
        return None;
    }
    let end: Vec<u8> = std::iter::once(b'"').chain(vec![b'#'; hashes]).collect();
    let body = &text[begin + 1..];
    let length = body.windows(end.len()).position(|window| window == end);
    Some(length.map_or(text.len(), |length| begin + 1 + length + end.len()))
}

/// Blanks what is between the brackets of `name!(…)` and of `macro_rules! name {…}`.
fn blank_macro_arguments(code: &mut [u8]) {
    let mut at = 0;
    while at < code.len() {
        at += 1;
        if let Some((open, close)) = macro_arguments(code, at - 1) {
            blank(&mut code[open..close][1.min(close - open)..]);
            at = close;
        }
    }
}

/// The brackets that belong to the `!` at `bang`.
fn macro_arguments(code: &[u8], bang: usize) -> Option<(usize, usize)> {
    let is_macro = code[bang] == b'!' && bang > 0 && is_name_byte(code[bang - 1]);
    if !is_macro {
        return None;
    }
    let mut open = next_visible(code, bang + 1);
    while open < code.len() && is_name_byte(code[open]) {
        open += 1;
    }
    let open = next_visible(code, open);
    matches!(code.get(open)?, b'(' | b'[' | b'{').then(|| (open, closing_bracket(code, open)))
}

/// The position from `at` on that is no space.
pub(super) fn next_visible(code: &[u8], at: usize) -> usize {
    let spaces = code[at..].iter().take_while(|b| b.is_ascii_whitespace());
    at + spaces.count()
}

/// The bracket that closes the one at `open`, or the last byte.
pub(super) fn closing_bracket(code: &[u8], open: usize) -> usize {
    let mut depth = 0;
    for (at, byte) in code.iter().enumerate().skip(open) {
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return at;
        }
    }
    code.len() - 1
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    fn visible(source: &str) -> String {
        let code = code_only(source);
        assert_eq!(code.len(), source.len(), "positions have to stay");
        let text = String::from_utf8_lossy(&code).into_owned();
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn what_is_no_code_becomes_spaces() {
        for (source, code) in [
            ("a // b\nc", "a c"),
            ("a /* b /* c */ d */ e", "a e"),
            ("a \"b \\\" c\" d", "a d"),
            ("a \"b\nc\" d", "a d"),
            ("a r\"b\\\" c", "a c"),
            ("a r#\"b \" c\"# d", "a d"),
            ("a br#\"b\"# c", "a c"),
            ("a b\"b\" c", "a b c"),
            ("a '\"' b '{' c '\\'' d '\\u{7b}' e", "a b c d e"),
            ("a 'é' b '😀' c", "a b c"),
            (
                "fn f<'a>(x: &'a u8, y: &'a u8)",
                "fn f<'a>(x: &'a u8, y: &'a u8)",
            ),
            ("r#type + bar\"x\"", "r#type + bar"),
        ] {
            assert_eq!(visible(source), code, "{source}");
        }
    }

    #[test]
    fn the_arguments_of_a_macro_are_no_code() {
        for (source, code) in [
            ("m!(fn a() {}) b", "m!( ) b"),
            ("m! { fn a() {} } b", "m! { } b"),
            (
                "macro_rules! m { () => { fn a() {} } } b",
                "macro_rules! m { } b",
            ),
            (
                "if !(a) { b } else if x != (c) { d }",
                "if !(a) { b } else if x != (c) { d }",
            ),
            ("if x == y && !{ a } { b }", "if x == y && !{ a } { b }"),
        ] {
            assert_eq!(visible(source), code, "{source}");
        }
    }

    #[test]
    fn unfinished_source_does_not_panic() {
        for source in [
            "\"", "'", "r#\"", "/*", "m!(", "'\\", "\"\\", "é'", "!", "b", "r", "'é",
        ] {
            assert_eq!(code_only(source).len(), source.len(), "{source}");
        }
    }
}
