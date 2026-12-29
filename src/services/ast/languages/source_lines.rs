//! C and C++ source, line by line.

use crate::utils::words::executable_text;

/// Number and text of each line that has code on it (BUG-009): without comments, the
/// contents of strings and preprocessor directives.
pub(super) fn code_lines(source: &str) -> impl Iterator<Item = (usize, String)> + '_ {
    let mut in_comment = false;
    let lines = source.lines().enumerate();
    lines.filter_map(move |(at, line)| {
        let text = executable_text(line, &mut in_comment);
        let text = text.trim();
        let is_code = !text.is_empty() && !text.starts_with('#');
        is_code.then(|| (at + 1, text.to_string()))
    })
}

/// How C and C++ keep a function or variable in its file.
pub(super) fn visibility(line: &str) -> String {
    let visibility = if line.contains("static ") {
        "private"
    } else {
        "public"
    };
    visibility.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_with_code_beside_a_comment_is_code() {
        let source = "#include <a.h>\nint a; /* one */\n/* two */\n// three\n/* four\nint b;\n*/\n\
                      int c; /* five\nint d;\nsix */ f(/*x=*/1);\nint e;\n";
        let expected = [(2, "int a;"), (8, "int c;"), (10, "f(1);"), (11, "int e;")];
        let expected = expected.map(|(line, text)| (line, text.to_string()));
        assert_eq!(code_lines(source).collect::<Vec<_>>(), expected);
    }

    #[test]
    fn a_static_name_is_private() {
        assert_eq!(visibility("static int a;"), "private");
        assert_eq!(visibility("int a;"), "public");
    }
}
