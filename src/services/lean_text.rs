//! What pmat reads in a line of Lean without a parser.

/// Strip block comment content from a line, updating nesting depth.
pub(crate) fn strip_lean_block_comments(line: &str, depth: &mut i32) -> String {
    let bytes = line.as_bytes();
    let mut result = String::with_capacity(line.len());
    let mut i = 0;

    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'-' {
            *depth += 1;
            i += 2;
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'-' && bytes[i + 1] == b'/' && *depth > 0 {
            *depth -= 1;
            i += 2;
            continue;
        }
        if *depth == 0 {
            result.push(bytes[i] as char);
        }
        i += 1;
    }

    result
}

/// Check if line contains "sorry" as a standalone word.
pub(crate) fn contains_sorry_word(line: &str) -> bool {
    crate::utils::words::positions_of_word(line, "sorry")
        .next()
        .is_some()
}

/// Skip a Lean double-quoted string literal starting at `chars[start] == '"'`.
pub(crate) fn skip_lean_string_literal(chars: &[char], start: usize) -> usize {
    let mut i = start + 1;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            i += 2;
            continue;
        }
        if chars[i] == '"' {
            return i + 1;
        }
        i += 1;
    }
    i
}
