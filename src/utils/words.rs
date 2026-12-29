//! Words and braces in a line of source text.

/// Where `word` stands in `line` with no ASCII letter, digit or underscore next to it.
pub(crate) fn positions_of_word<'a>(
    line: &'a str,
    word: &'a str,
) -> impl Iterator<Item = usize> + 'a {
    let is_part = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    line.match_indices(word)
        .map(|(at, _)| at)
        .filter(move |&at| {
            let (before, after) = (&line.as_bytes()[..at], &line.as_bytes()[at + word.len()..]);
            !before.last().is_some_and(is_part) && !after.first().is_some_and(is_part)
        })
}

/// The executable text of one line: `//` tails and `/* … */` regions removed,
/// and string literals blanked.
///
/// `in_block` carries block-comment state between lines, which is why this is a
/// scan rather than a per-line `starts_with("//")` test. The old scanner tested
/// only `starts_with("//")`, and only on two of its three trigger groups, so a
/// `*` continuation line inside a doc block — the normal shape of this
/// codebase's `/** … */` and the `//!` headers — was scanned as code. Measured
/// over the 1,904 definitions CB-200 gates, comment lines contributed **534
/// spurious decision points across 391 functions**.
///
/// String literals are blanked because `"http://…"` would otherwise truncate a
/// real line of code at its `//`, and a literal containing `||` would score as
/// a branch.
pub(crate) fn executable_text(line: &str, in_block: &mut bool) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        let next = chars.peek().copied();
        match (*in_block, in_string, c, next) {
            (true, _, '*', Some('/')) => {
                *in_block = false;
                chars.next();
            }
            (true, ..) => {}
            // A backslash escapes the next character, including a closing quote.
            (_, true, '\\', _) => {
                chars.next();
            }
            (_, true, '"', _) => in_string = false,
            (_, true, ..) => {}
            // The quote in `'"'` opens no string.
            (_, _, '\'', Some('"')) => {
                chars.next();
            }
            (_, _, '"', _) => in_string = true,
            (_, _, '/', Some('/')) => break, // rest of line is comment
            (_, _, '/', Some('*')) => {
                *in_block = true;
                chars.next();
            }
            _ => out.push(c),
        }
    }
    out
}

/// How many more braces a line opens than it closes.
pub(crate) fn brace_balance(line: &str) -> i32 {
    line.bytes().fold(0, |balance, byte| match byte {
        b'{' => balance + 1,
        b'}' => balance - 1,
        _ => balance,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_and_strings_are_not_executable() {
        let texts = |source: &str| -> Vec<String> {
            let mut in_block = false;
            let lines = source.lines();
            lines
                .map(|line| executable_text(line, &mut in_block))
                .collect()
        };
        assert_eq!(texts("a /* b */ c // d"), ["a  c "]);
        assert_eq!(texts("a /* b\n * c\n d */ e"), ["a ", "", " e"]);
        assert_eq!(texts(r#"a("x \" // y", b)"#), ["a(, b)"]);
        assert_eq!(texts(r#"if (c == '"') {"#), ["if (c == ') {"]);
    }

    #[test]
    fn braces_are_balanced_when_each_is_closed() {
        for (line, balance) in [
            ("", 0),
            ("a {", 1),
            ("}", -1),
            ("{ {} }", 0),
            ("} else {{", 1),
        ] {
            assert_eq!(brace_balance(line), balance, "{line}");
        }
    }

    #[test]
    fn a_word_has_no_letter_digit_or_underscore_beside_it() {
        let found = |line| positions_of_word(line, "null").collect::<Vec<_>>();
        assert_eq!(found("null"), [0]);
        assert_eq!(found("x = null, (null)"), [4, 11]);
        assert_eq!(found("é null é"), [3]);
        for line in ["", "nul", "nullable", "is_null", "null_", "null1", "Xnull"] {
            assert!(found(line).is_empty(), "{line}");
        }
    }
}
