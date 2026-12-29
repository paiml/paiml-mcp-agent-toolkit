//! Pure-Rust Lean 4 declaration extractor for `pmat analyze duplicates` / `CB-306` (#2859).
//!
//! Extracts `theorem`, `lemma`, `def`, and `abbrev` blocks from `.lean` files,
//! strips comments, normalizes identifiers for alpha-renamed clone detection,
//! and emits standard [`Function`] records for the shared duplicate engine.

use super::read::{hash, Function};
use super::Options;
use crate::services::lean_text::strip_lean_comments_and_strings;
use std::collections::HashMap;

const LEAN_KEYWORDS: &[&str] = &[
    "theorem",
    "lemma",
    "def",
    "abbrev",
    "private",
    "protected",
    "noncomputable",
    "partial",
    "where",
    "by",
    "fun",
    "let",
    "in",
    "if",
    "then",
    "else",
    "match",
    "with",
    "do",
    "return",
    "have",
    "show",
    "from",
    "exact",
    "apply",
    "intro",
    "intros",
    "rw",
    "simp",
    "rfl",
    "cases",
    "induction",
    "constructor",
    "exists",
    "forall",
    "Type",
    "Prop",
    "Sort",
    "True",
    "False",
    "Nat",
    "Int",
    "Bool",
    "String",
    "List",
    "Option",
    "trivial",
    "omega",
    "linarith",
    "ring",
    "decide",
];

fn is_lean_test_path(file: &str) -> bool {
    file.split('/').any(|seg| {
        let lower = seg.to_ascii_lowercase();
        matches!(lower.as_str(), "test" | "tests" | "fixtures")
    })
}

fn parse_decl_name(trimmed: &str) -> Option<String> {
    let mut rest = trimmed;
    while rest.starts_with("@[") {
        let close = rest.find(']')?;
        rest = rest[close + 1..].trim_start();
    }
    for prefix in [
        "private ",
        "protected ",
        "noncomputable ",
        "partial ",
        "scoped ",
        "local ",
    ] {
        if let Some(after) = rest.strip_prefix(prefix) {
            rest = after.trim_start();
        }
    }
    let kw = ["theorem ", "lemma ", "def ", "abbrev "]
        .into_iter()
        .find(|k| rest.starts_with(k))?;
    let after = rest[kw.len()..].trim_start();
    let name = after
        .split(|c: char| c.is_whitespace() || matches!(c, ':' | '(' | '{' | '['))
        .next()
        .unwrap_or("");
    (!name.is_empty()).then(|| name.to_string())
}

fn flush_ident_token(cur: &mut String, own_name: &str, tokens: &mut Vec<(bool, String)>) {
    if cur.is_empty() {
        return;
    }
    let word = std::mem::take(cur);
    if word == own_name {
        return;
    }
    let is_fixed =
        LEAN_KEYWORDS.contains(&word.as_str()) || word.starts_with(|c: char| c.is_ascii_digit());
    tokens.push((is_fixed, word));
}

fn tokenize_lean_body(body: &str, own_name: &str) -> Vec<(bool, String)> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    for ch in body.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '\'' {
            cur.push(ch);
            continue;
        }
        flush_ident_token(&mut cur, own_name, &mut tokens);
        if !ch.is_whitespace() {
            tokens.push((true, ch.to_string()));
        }
    }
    flush_ident_token(&mut cur, own_name, &mut tokens);
    tokens
}

fn build_lean_function(
    file: &str,
    name: String,
    start_line: usize,
    end_line: usize,
    body: &str,
    test: bool,
) -> Function {
    let raw = tokenize_lean_body(body, &name);
    let mut numbers: HashMap<&str, String> = HashMap::new();
    let mut renamed = Vec::with_capacity(raw.len());
    let mut loose = Vec::with_capacity(raw.len());
    for (is_fixed, tok) in &raw {
        if *is_fixed {
            renamed.push(tok.clone());
            loose.push(tok.as_str());
        } else {
            let next = numbers.len();
            let id = numbers
                .entry(tok.as_str())
                .or_insert_with(|| format!("${next}"));
            renamed.push(id.clone());
            loose.push("$");
        }
    }
    let mut shingles: Vec<u64> = loose
        .windows(5)
        .map(|run| hash(run.iter().copied()))
        .collect();
    shingles.sort_unstable();
    shingles.dedup();

    Function {
        file: file.to_string(),
        name,
        line: start_line,
        end_line,
        test,
        tokens: raw.len(),
        exact: hash(raw.iter().map(|(_, t)| t.as_str())),
        renamed: hash(renamed.iter().map(String::as_str)),
        shingles,
        outer: None,
    }
}

fn is_lean_scope_directive(trimmed: &str) -> bool {
    trimmed.starts_with("namespace ")
        || trimmed.starts_with("end")
        || trimmed.starts_with("import ")
        || trimmed.starts_with("open ")
}

fn process_lean_line(
    raw_line: &str,
    trimmed: &str,
    line_no: usize,
    blocks: &mut Vec<(String, usize, usize, String)>,
) {
    if !raw_line.starts_with(char::is_whitespace) {
        if let Some(name) = parse_decl_name(trimmed) {
            blocks.push((name, line_no, line_no, trimmed.to_string()));
            return;
        }
        if is_lean_scope_directive(trimmed) {
            return;
        }
    }
    if !trimmed.is_empty() {
        if let Some(cur) = blocks.last_mut() {
            cur.2 = line_no;
            cur.3.push('\n');
            cur.3.push_str(trimmed);
        }
    }
}

/// Extract Lean 4 proof/definition blocks from `source` for duplicate detection.
pub(super) fn read_lean_file(
    file: &str,
    source: &str,
    options: &Options,
) -> (Vec<Function>, Option<&'static str>) {
    let test = is_lean_test_path(file);
    let mut depth = 0i32;
    let mut blocks: Vec<(String, usize, usize, String)> = Vec::new();

    for (idx, raw_line) in source.lines().enumerate() {
        let code = strip_lean_comments_and_strings(raw_line, &mut depth);
        process_lean_line(raw_line, code.trim(), idx + 1, &mut blocks);
    }

    let found = blocks
        .into_iter()
        .map(|(name, start, end, body)| build_lean_function(file, name, start, end, &body, test))
        .filter(|f| {
            f.lines() >= options.min_lines
                && f.tokens >= options.min_tokens
                && options.max_tokens.is_none_or(|most| f.tokens <= most)
        })
        .collect();
    (found, None)
}

#[cfg(test)]
mod tests {
    use super::super::project::compare;
    use super::super::{Options, Scope};

    #[test]
    fn f_lean_12_detects_exact_and_renamed_duplicate_lean_proofs() {
        let src_a = "\
theorem add_zero_left (n : Nat) : 0 + n = n := by
  induction n with
  | zero => rfl
  | succ k ih =>
    simp [Nat.add_succ, ih]
";
        let src_b = "\
theorem zero_add_renamed (m : Nat) : 0 + m = m := by
  induction m with
  | zero => rfl
  | succ j ih2 =>
    simp [Nat.add_succ, ih2]
";
        let options = Options {
            scope: Scope::Renamed,
            min_lines: 3,
            min_tokens: 10,
            ..Options::default()
        };
        let report = compare(
            &[
                ("A.lean".to_string(), src_a.to_string()),
                ("B.lean".to_string(), src_b.to_string()),
            ],
            Some(&options),
        );
        assert_eq!(
            report.duplicate_blocks.len(),
            1,
            "alpha-renamed duplicate Lean proofs must be detected: {report:?}"
        );
        assert_eq!(report.duplicate_blocks[0].locations.len(), 2);
    }
}
