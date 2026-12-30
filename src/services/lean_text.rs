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

/// Advance one token in a Lean line; returns `None` when a `--` line comment starts.
fn advance_lean_token(
    chars: &[char],
    i: usize,
    depth: &mut i32,
    out: &mut String,
) -> Option<usize> {
    let next = chars.get(i + 1).copied();
    if *depth == 0 && chars[i] == '"' {
        out.push(' ');
        return Some(skip_lean_string_literal(chars, i));
    }
    if chars[i] == '/' && next == Some('-') {
        if *depth == 0 {
            out.push(' ');
        }
        *depth += 1;
        return Some(i + 2);
    }
    if chars[i] == '-' && next == Some('/') && *depth > 0 {
        *depth -= 1;
        return Some(i + 2);
    }
    if *depth == 0 && chars[i] == '-' && next == Some('-') {
        return None;
    }
    if *depth == 0 {
        out.push(chars[i]);
    }
    Some(i + 1)
}

/// Strip `--` line comments, nested `/- ... -/` block comments, and `"..."` string literals.
pub(crate) fn strip_lean_comments_and_strings(line: &str, depth: &mut i32) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < chars.len() {
        let Some(next_i) = advance_lean_token(&chars, i, depth, &mut out) else {
            break;
        };
        i = next_i;
    }
    out
}

const LEAN_ESCAPE_WORDS: &[&str] = &["sorry", "admit", "sorryAx", "native_decide", "unsafe"];
const LEAN_ESCAPE_ATTRS: &[&str] = &["implemented_by", "extern"];

/// Find the byte index of the `]` matching an opening `[` (with `s` starting right after `[`).
pub(crate) fn find_matching_bracket(s: &str) -> Option<usize> {
    let mut depth = 1usize;
    for (idx, b) in s.bytes().enumerate() {
        match b {
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(idx);
                }
            }
            _ => {}
        }
    }
    None
}

/// Strip one or more leading `@[...]` Lean attributes (supporting nested brackets).
pub(crate) fn strip_leading_attrs(mut s: &str) -> &str {
    while let Some(after_open) = s.strip_prefix("@[") {
        let Some(close) = find_matching_bracket(after_open) else {
            break;
        };
        s = after_open[close + 1..].trim_start();
    }
    s
}

/// Return true when `out` ends with an alphanumeric identifier followed by `!`
/// (e.g. `s!`, `m!`), indicating a Lean interpolated string prefix before `"`.
pub(crate) fn is_interp_str_prefix(out: &str) -> bool {
    out.len() >= 2
        && out.ends_with('!')
        && out[..out.len() - 1]
            .chars()
            .last()
            .is_some_and(char::is_alphanumeric)
}

/// Return the first Lean proof escape hatch present in comment/string-stripped code.
pub(crate) fn find_lean_escape_hatch(code: &str) -> Option<&'static str> {
    use crate::utils::words::positions_of_word;
    if let Some(&w) = LEAN_ESCAPE_WORDS
        .iter()
        .find(|&&w| positions_of_word(code, w).next().is_some())
    {
        return Some(w);
    }
    let mut rest = code;
    while let Some(idx) = rest.find("@[") {
        let after = &rest[idx + 2..];
        let end = find_matching_bracket(after).unwrap_or(after.len());
        let body = &after[..end];
        if let Some(&a) = LEAN_ESCAPE_ATTRS
            .iter()
            .find(|&&a| positions_of_word(body, a).next().is_some())
        {
            return Some(a);
        }
        rest = &after[end..];
    }
    None
}
