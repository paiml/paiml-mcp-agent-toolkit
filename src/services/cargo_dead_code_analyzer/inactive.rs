//! The lines that a set of `cfg` values leaves out of a compilation.
//!
//! Code that is dead with one set of features and does not exist with another is dead. Code that
//! exists there and is not reported is used. This tells the two apart.

use crate::cli::analysis::symbol_table::{mask_non_code, CommentSyntax};
use std::collections::BTreeSet;
use std::ops::RangeInclusive;
use syn::{punctuated::Punctuated, Expr, ExprLit, Lit, Meta, MetaList, Token};

/// The lines, counted from 1, of everything whose `#[cfg(…)]` is false.
pub(super) fn inactive_lines(source: &str, cfgs: &BTreeSet<String>) -> Vec<RangeInclusive<usize>> {
    let code = mask_non_code(source, CommentSyntax::Rust);
    let line_of = |at: usize| 1 + code[..at].iter().filter(|&&b| b == b'\n').count();
    let mut found = Vec::new();
    for (start, _) in String::from_utf8_lossy(&code).match_indices("#[cfg(") {
        let end = end_of_group(&code, start + 1);
        let predicate = source.get(start + 2..end - 1).unwrap_or_default();
        if syn::parse_str(predicate).is_ok_and(|meta| !holds(&meta, cfgs)) {
            found.push(line_of(start)..=line_of(end_of_item(&code, end)));
        }
    }
    found
}

/// Is the predicate true? One that this does not know counts as true: then its code exists.
fn holds(meta: &Meta, cfgs: &BTreeSet<String>) -> bool {
    match meta {
        Meta::Path(path) => name(path).is_none_or(|name| cfgs.contains(&name)),
        Meta::NameValue(pair) => {
            let value = text(&pair.value).map(|value| format!("={value:?}"));
            let pair = name(&pair.path).zip(value);
            pair.is_none_or(|(name, value)| cfgs.contains(&(name + &value)))
        }
        Meta::List(list) => list_holds(list, cfgs),
    }
}

/// `any(…)`, `not(…)`, `all(…)`, and `cfg(…)` itself, which is as `all(…)`.
fn list_holds(list: &MetaList, cfgs: &BTreeSet<String>) -> bool {
    let parse = Punctuated::<Meta, Token![,]>::parse_terminated;
    let Ok(inner) = list.parse_args_with(parse) else {
        return true;
    };
    let mut inner = inner.iter().map(|meta| holds(meta, cfgs));
    match name(&list.path).as_deref() {
        Some("any") => inner.any(|x| x),
        Some("not") => !inner.all(|x| x),
        _ => inner.all(|x| x),
    }
}

fn name(path: &syn::Path) -> Option<String> {
    path.get_ident().map(ToString::to_string)
}

fn text(value: &Expr) -> Option<String> {
    match value {
        Expr::Lit(ExprLit {
            lit: Lit::Str(text),
            ..
        }) => Some(text.value()),
        _ => None,
    }
}

/// Just past the bracket that closes the one at `open`.
pub(super) fn end_of_group(code: &[u8], open: usize) -> usize {
    let mut depth = 0usize;
    for (at, b) in code.iter().enumerate().skip(open) {
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 {
            return at + 1;
        }
    }
    code.len()
}

/// The last byte of what follows an attribute: an item, a statement, a field or a variant.
pub(super) fn end_of_item(code: &[u8], start: usize) -> usize {
    let mut at = start;
    // The comma in `Result<A, B>` ends nothing.
    let mut generics = 0_usize;
    while at < code.len() {
        match code[at] {
            b'(' | b'[' => {
                at = end_of_group(code, at);
                continue;
            }
            b'{' => return end_of_group(code, at) - 1,
            b',' if generics > 0 => {}
            b';' | b',' | b'}' | b')' => return at,
            b'<' => generics += 1,
            b'>' if code[..at].ends_with(b"=") => generics = 0,
            b'>' if !code[..at].ends_with(b"-") => generics = generics.saturating_sub(1),
            _ => {}
        }
        at += 1;
    }
    code.len().saturating_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(source: &str) -> Vec<(usize, usize)> {
        let cfgs = ["unix", "feature=\"on\"", "target_os=\"linux\""];
        let found = inactive_lines(source, &cfgs.map(String::from).into());
        found.into_iter().map(RangeInclusive::into_inner).collect()
    }

    #[test]
    fn an_item_ends_at_its_brace_or_its_semicolon() {
        let source =
            "#[cfg(feature = \"off\")]\n#[inline]\nfn a(x: [u8; 2]) {\n  b;\n}\nfn c() {}\n\
            #[cfg(test)]\nmod t;\nfn d() {}\n";
        assert_eq!(lines(source), [(1, 5), (7, 8)]);
    }

    #[test]
    fn a_comma_between_types_ends_nothing() {
        let off = "#[cfg(windows)]\n";
        let function = "fn a<T, U>(t: T) -> Result<fn(T) -> U, U>\n{\n  b\n}\nfn c() {}\n";
        assert_eq!(lines(&format!("{off}{function}")), [(1, 5)]);
        let fields = "struct S {\n#[cfg(windows)]\na: Map<A, B>,\nb: u8,\n}\n";
        assert_eq!(lines(fields), [(2, 3)]);
        let arms = "match x {\n#[cfg(windows)]\nn if n < 2 => 1,\n_ => 2,\n}\n";
        assert_eq!(lines(arms), [(2, 3)]);
    }

    #[test]
    fn predicates_nest() {
        let on = "all(unix, any(windows, feature = \"on\"), not(feature = \"off\"))";
        assert!(lines(&format!("#[cfg({on})]\nfn a() {{}}")).is_empty());
        assert_eq!(lines(&format!("#[cfg(not({on}))]\nfn a() {{}}")), [(1, 2)]);
        assert!(lines("#[cfg(target_os = \"linux\")]\nfn a() {}").is_empty());
    }

    #[test]
    fn a_cfg_in_a_string_or_a_comment_is_none() {
        assert!(lines("// #[cfg(test)]\nconst A: &str = \"#[cfg(test)]\";\n").is_empty());
    }
}
