//! Pure-Rust Lean 4 declaration extractor for `pmat analyze duplicates` / `CB-306` (#2859).
//!
//! Extracts `theorem`, `lemma`, `def`, and `abbrev` blocks from `.lean` files,
//! strips comments, normalizes identifiers for alpha-renamed clone detection,
//! and emits standard [`Function`] records for the shared duplicate engine.

use super::read::{hash, Function};
use super::Options;
use std::collections::HashMap;

const LEAN_KEYWORDS: &[&str] = &[
    "$",
    "$DECL",
    "$SELF",
    "theorem",
    "lemma",
    "def",
    "abbrev",
    "private",
    "protected",
    "noncomputable",
    "partial",
    "unsafe",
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

fn find_matching_bracket(s: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (idx, ch) in s.char_indices() {
        if ch == '[' {
            depth += 1;
        } else if ch == ']' {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(idx);
            }
        }
    }
    None
}

fn strip_leading_attrs(mut rest: &str) -> &str {
    while rest.starts_with("@[") {
        let Some(close) = find_matching_bracket(&rest[1..]) else {
            break;
        };
        rest = rest[close + 2..].trim_start();
    }
    rest
}

fn strip_one_modifier(rest: &str) -> Option<&str> {
    const MODS: &[&str] = &[
        "private ",
        "protected ",
        "public ",
        "meta ",
        "noncomputable ",
        "partial ",
        "unsafe ",
        "scoped ",
        "local ",
    ];
    MODS.iter()
        .find_map(|p| rest.strip_prefix(p))
        .map(str::trim_start)
}

struct ParsedDecl {
    full_name: String,
    short_name: String,
    normalized_line: String,
}

fn parse_decl_header(trimmed: &str) -> Option<ParsedDecl> {
    let mut rest = strip_leading_attrs(trimmed);
    while let Some(next) = strip_one_modifier(rest) {
        rest = next;
    }
    let kw = ["theorem ", "lemma ", "def ", "abbrev "]
        .into_iter()
        .find(|k| rest.starts_with(k))?;
    let after = rest[kw.len()..].trim_start();
    let raw_name = after
        .split(|c: char| c.is_whitespace() || matches!(c, ':' | '(' | '{' | '[' | '<'))
        .next()
        .unwrap_or("");
    let clean = raw_name.trim_end_matches('.');
    let short_name = clean.rsplit('.').next().unwrap_or(clean);
    if short_name.is_empty() {
        return None;
    }
    let tail = &after[raw_name.len()..];
    Some(ParsedDecl {
        full_name: clean.to_string(),
        short_name: short_name.to_string(),
        normalized_line: format!("{kw}$DECL{tail}"),
    })
}

fn flush_ident_token(cur: &mut String, own_short: &str, tokens: &mut Vec<(bool, String)>) {
    if cur.is_empty() {
        return;
    }
    let word = std::mem::take(cur);
    if word == own_short {
        tokens.push((true, "$SELF".to_string()));
        return;
    }
    let is_fixed =
        LEAN_KEYWORDS.contains(&word.as_str()) || word.starts_with(|c: char| c.is_ascii_digit());
    tokens.push((is_fixed, word));
}

fn starts_bytes(bytes: &[u8], i: usize, a: u8, b: u8) -> bool {
    i + 1 < bytes.len() && bytes[i] == a && bytes[i + 1] == b
}

fn step_block_comment(bytes: &[u8], i: &mut usize, depth: &mut i32) {
    if starts_bytes(bytes, *i, b'/', b'-') {
        *depth += 1;
        *i += 2;
    } else if starts_bytes(bytes, *i, b'-', b'/') {
        *depth -= 1;
        *i += 2;
    } else {
        *i += 1;
    }
}

fn is_interp_str_prefix(out: &str) -> bool {
    out.len() >= 2
        && out.ends_with('!')
        && out[..out.len() - 1]
            .chars()
            .last()
            .is_some_and(char::is_alphanumeric)
}

fn in_str_body(str_stack: &[(bool, usize)]) -> bool {
    str_stack.last().is_some_and(|&(_, braces)| braces == 0)
}

fn step_string_literal(
    line: &str,
    i: &mut usize,
    str_stack: &mut Vec<(bool, usize)>,
    out: &mut String,
) {
    let ch = line[*i..].chars().next().unwrap_or('\0');
    out.push(ch);
    *i += ch.len_utf8();
    if ch == '\\' && *i < line.len() {
        let esc = line[*i..].chars().next().unwrap_or('\0');
        out.push(esc);
        *i += esc.len_utf8();
    } else if ch == '{' && str_stack.last().is_some_and(|&(interp, _)| interp) {
        if let Some((_, braces)) = str_stack.last_mut() {
            *braces = 1;
        }
    } else if ch == '"' {
        str_stack.pop();
    }
}

fn char_lit_byte_len(s: &str) -> Option<usize> {
    let rest = s.strip_prefix('\'')?;
    let mut chars = rest.chars();
    let first = chars.next()?;
    if first == '\\' {
        let esc = chars.next()?;
        return (chars.next() == Some('\'')).then_some(3 + esc.len_utf8());
    }
    (first != '\'' && first != '\n' && chars.next() == Some('\'')).then_some(2 + first.len_utf8())
}

fn update_interp_brace(b: u8, str_stack: &mut [(bool, usize)]) {
    let Some((_, braces)) = str_stack.last_mut() else {
        return;
    };
    if *braces == 0 {
        return;
    }
    if b == b'{' {
        *braces += 1;
    } else if b == b'}' {
        *braces -= 1;
    }
}

fn step_code_char(
    line: &str,
    bytes: &[u8],
    i: &mut usize,
    depth: &mut i32,
    str_stack: &mut Vec<(bool, usize)>,
    out: &mut String,
) -> bool {
    let prev_is_ident = out.chars().last().is_some_and(is_lean_ident_cont);
    if bytes[*i] == b'\'' && !prev_is_ident {
        if let Some(len) = char_lit_byte_len(&line[*i..]) {
            out.push_str(&line[*i..*i + len]);
            *i += len;
            return true;
        }
    }
    if bytes[*i] == b'"' {
        str_stack.push((is_interp_str_prefix(out), 0));
        out.push('"');
        *i += 1;
    } else if starts_bytes(bytes, *i, b'-', b'-') {
        return false;
    } else if starts_bytes(bytes, *i, b'/', b'-') {
        *depth = 1;
        *i += 2;
    } else {
        update_interp_brace(bytes[*i], str_stack);
        let ch = line[*i..].chars().next().unwrap_or('\0');
        out.push(ch);
        *i += ch.len_utf8();
    }
    true
}

fn strip_lean_comments_preserve_strings(
    line: &str,
    depth: &mut i32,
    str_stack: &mut Vec<(bool, usize)>,
) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < bytes.len() {
        if *depth > 0 {
            step_block_comment(bytes, &mut i, depth);
        } else if in_str_body(str_stack) {
            step_string_literal(line, &mut i, str_stack, &mut out);
        } else if !step_code_char(line, bytes, &mut i, depth, str_stack, &mut out) {
            break;
        }
    }
    out
}

fn consume_string_literal(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut lit = String::from("\"");
    while let Some(ch) = chars.next() {
        lit.push(ch);
        if ch == '\\' {
            if let Some(esc) = chars.next() {
                lit.push(esc);
            }
        } else if ch == '"' {
            break;
        }
    }
    lit
}

fn is_lean_ident_start(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '$')
}

fn is_lean_ident_cont(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '\'' | '$' | '?' | '!')
}

fn is_ident_char_for(ch: char, cur_empty: bool) -> bool {
    if cur_empty {
        is_lean_ident_start(ch)
    } else {
        is_lean_ident_cont(ch)
    }
}

fn step_body_token(
    rest: &str,
    own_short: &str,
    cur: &mut String,
    tokens: &mut Vec<(bool, String)>,
) -> usize {
    if cur.is_empty() && rest.starts_with('\'') {
        if let Some(len) = char_lit_byte_len(rest) {
            tokens.push((true, rest[..len].to_string()));
            return len;
        }
    }
    let ch = rest.chars().next().unwrap_or('\0');
    if ch == '"' {
        flush_ident_token(cur, own_short, tokens);
        let mut sub = rest[1..].chars().peekable();
        let lit = consume_string_literal(&mut sub);
        let len = lit.len();
        tokens.push((true, lit));
        return len;
    }
    if is_ident_char_for(ch, cur.is_empty()) {
        cur.push(ch);
    } else {
        flush_ident_token(cur, own_short, tokens);
        if !ch.is_whitespace() {
            tokens.push((true, ch.to_string()));
        }
    }
    ch.len_utf8()
}

fn tokenize_lean_body(body: &str, own_short: &str) -> Vec<(bool, String)> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut i = 0;
    while i < body.len() {
        i += step_body_token(&body[i..], own_short, &mut cur, &mut tokens);
    }
    flush_ident_token(&mut cur, own_short, &mut tokens);
    tokens
}

fn build_lean_function(
    file: &str,
    name: String,
    short_name: &str,
    start_line: usize,
    end_line: usize,
    body: &str,
    test: bool,
) -> Function {
    let raw = tokenize_lean_body(body, short_name);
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

fn is_top_level_boundary(trimmed: &str) -> bool {
    if matches!(
        trimmed,
        "end"
            | "section"
            | "mutual"
            | "initialize"
            | "builtin_initialize"
            | "noncomputable"
            | "partial"
            | "unsafe"
            | "private"
            | "protected"
            | "scoped"
            | "local"
    ) || trimmed.starts_with("end ")
    {
        return true;
    }
    const BOUNDARIES: &[&str] = &[
        "@[",
        "namespace ",
        "section ",
        "import ",
        "open ",
        "variable ",
        "universe ",
        "universes ",
        "alias ",
        "structure ",
        "inductive ",
        "class ",
        "instance",
        "axiom ",
        "opaque ",
        "example",
        "set_option ",
        "attribute ",
        "initialize ",
        "builtin_initialize ",
        "deriving ",
        "export ",
        "notation",
        "macro",
        "syntax ",
        "elab",
        "infix",
        "prefix",
        "postfix",
        "private ",
        "protected ",
        "public ",
        "meta ",
        "noncomputable ",
        "partial ",
        "unsafe ",
        "scoped ",
        "local ",
        "#",
    ];
    BOUNDARIES.iter().any(|p| trimmed.starts_with(p))
}

struct LeanBlock {
    name: String,
    short_name: String,
    start_line: usize,
    end_line: usize,
    body: String,
}

fn process_lean_line(
    raw_line: &str,
    trimmed: &str,
    line_no: usize,
    blocks: &mut Vec<LeanBlock>,
    active: &mut Option<(usize, usize)>,
) {
    if trimmed.is_empty() {
        return;
    }
    let indent = raw_line.len() - raw_line.trim_start().len();
    if let Some(decl) = parse_decl_header(trimmed) {
        blocks.push(LeanBlock {
            name: decl.full_name,
            short_name: decl.short_name,
            start_line: line_no,
            end_line: line_no,
            body: decl.normalized_line,
        });
        *active = Some((blocks.len() - 1, indent));
        return;
    }
    if active.is_some_and(|(_, blk_indent)| indent <= blk_indent) && is_top_level_boundary(trimmed)
    {
        *active = None;
        return;
    }
    if let Some((idx, _)) = *active {
        blocks[idx].end_line = line_no;
        blocks[idx].body.push('\n');
        blocks[idx].body.push_str(trimmed);
    }
}

fn append_multiline_string_line(
    code: &str,
    line_no: usize,
    blocks: &mut [LeanBlock],
    active: Option<(usize, usize)>,
) {
    if let Some((b_idx, _)) = active {
        blocks[b_idx].end_line = line_no;
        blocks[b_idx].body.push('\n');
        blocks[b_idx].body.push_str(code);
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
    let mut str_stack: Vec<(bool, usize)> = Vec::new();
    let mut blocks: Vec<LeanBlock> = Vec::new();
    let mut active: Option<(usize, usize)> = None;

    for (idx, raw_line) in source.lines().enumerate() {
        let was_in_str = in_str_body(&str_stack);
        let code = strip_lean_comments_preserve_strings(raw_line, &mut depth, &mut str_stack);
        if was_in_str {
            append_multiline_string_line(&code, idx + 1, &mut blocks, active);
        } else {
            process_lean_line(raw_line, code.trim(), idx + 1, &mut blocks, &mut active);
        }
    }

    let found = blocks
        .into_iter()
        .map(|b| {
            build_lean_function(
                file,
                b.name,
                &b.short_name,
                b.start_line,
                b.end_line,
                &b.body,
                test,
            )
        })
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

@[simp]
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
        let report = compare(&[("A.lean".to_string(), src_a.to_string())], Some(&options));
        assert_eq!(
            report.duplicate_blocks.len(),
            1,
            "alpha-renamed duplicate Lean proofs (even separated by @[simp]) must be detected: {report:?}"
        );
        assert_eq!(report.duplicate_blocks[0].locations.len(), 2);
    }

    #[test]
    fn f_lean_12_recursive_calls_do_not_collide_with_non_recursive_defs() {
        let src = "\
noncomputable private def rec_fn (n : Nat) : Nat :=
  match n with
  | 0 => 0
  | k + 1 => rec_fn k

noncomputable private def nonrec_fn (n : Nat) : Nat :=
  match n with
  | 0 => 0
  | k + 1 => k
";
        let options = Options {
            scope: Scope::Renamed,
            min_lines: 3,
            min_tokens: 5,
            ..Options::default()
        };
        let report = compare(&[("Rec.lean".to_string(), src.to_string())], Some(&options));
        assert!(
            report.duplicate_blocks.is_empty(),
            "recursive call must not be erased into non-recursive clone: {report:?}"
        );
    }

    #[test]
    fn f_lean_12_unicode_binders_alpha_rename_cleanly() {
        let src = "\
theorem id_alpha {α : Type} (h₁ : α) : α := by
  have x := h₁
  exact x

theorem id_beta {β : Type} (h₂ : β) : β := by
  have y := h₂
  exact y
";
        let options = Options {
            scope: Scope::Renamed,
            min_lines: 3,
            min_tokens: 5,
            ..Options::default()
        };
        let report = compare(&[("Uni.lean".to_string(), src.to_string())], Some(&options));
        assert_eq!(
            report.duplicate_blocks.len(),
            1,
            "Unicode binders α/β and h₁/h₂ must alpha-rename identically: {report:?}"
        );
    }
}
