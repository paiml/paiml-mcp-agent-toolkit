#![cfg_attr(coverage_nightly, coverage(off))]
//! Reading Lean source line by line: comments and `sorry`.

/// The number of lines with `sorry`, an admitted proof. Comments (`--`, `/- … -/`) and names such as `sorryAx` do not count.
#[provable_contracts_macros::contract("counting-v1.yaml", equation = "matching_at_most_all")]
pub(crate) fn count_lean_sorry(source: &str) -> usize {
    let mut depth = 0;
    source
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("--"))
        .filter(|line| {
            let code = strip_lean_block_comments(line, &mut depth);
            depth == 0 && contains_sorry_word(&code)
        })
        .count()
}

/// The part of `line` that is outside `/- … -/`. `depth` is the nesting at the start of the line, and is updated.
pub(crate) fn strip_lean_block_comments(line: &str, depth: &mut i32) -> String {
    let mut result = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("/-") {
            *depth += 1;
            rest = after;
        } else if let Some(after) = rest.strip_prefix("-/").filter(|_| *depth > 0) {
            *depth -= 1;
            rest = after;
        } else {
            if *depth == 0 {
                result.push(c);
            }
            rest = &rest[c.len_utf8()..];
        }
    }
    result
}

/// Whether `line` has `sorry` as a word of its own, not as a part of a name.
pub(crate) fn contains_sorry_word(line: &str) -> bool {
    let in_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    line.match_indices("sorry").any(|(at, word)| {
        !line[..at].ends_with(in_name) && !line[at + word.len()..].starts_with(in_name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_are_left_out_and_the_depth_is_kept() {
        for (line, before, text, after) in [
            ("def foo : Nat := 42", 0, "def foo : Nat := 42", 0),
            ("a /- hidden -/ b", 0, "a  b", 0),
            ("before /- start", 0, "before ", 1),
            ("end -/ rest", 1, " rest", 0),
            ("a /- b /- c -/ d -/ e", 0, "a  e", 0),
            ("x -/ y", 0, "x -/ y", 0),
            ("∀ x, x ≤ x /- ü -/ → é", 0, "∀ x, x ≤ x  → é", 0),
        ] {
            let mut depth = before;
            assert_eq!(strip_lean_block_comments(line, &mut depth), text, "{line}");
            assert_eq!(depth, after, "{line}");
        }
    }

    #[test]
    fn sorry_is_counted_once_per_line_and_not_in_comments() {
        let source = "theorem a := sorry sorry\n-- sorry\n/- sorry\nsorry -/\n  exact sorry\ndef sorryAx := 1\n";
        assert_eq!(count_lean_sorry(source), 2);
        assert_eq!(count_lean_sorry(""), 0);
    }

    #[test]
    fn sorry_counts_only_as_a_word() {
        for line in ["theorem t := by sorry", "sorry", " sorry ", "-- sorry", "(sorry)", "sorry_x sorry"] {
            assert!(contains_sorry_word(line), "{line}");
        }
        for line in ["sorrysame", "presorry", "sorry_helper", "_sorry", "def foo := 42", ""] {
            assert!(!contains_sorry_word(line), "{line}");
        }
    }
}
