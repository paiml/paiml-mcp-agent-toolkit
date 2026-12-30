//! Pure-Rust Lean 4 reference graph and dead-code analysis (#2859).
//!
//! Policy (F-LEAN-12):
//! - Exported `theorem`, `lemma`, `def`, `abbrev`, `structure`, `inductive`,
//!   `class`, `instance`, `opaque`, and `axiom` declarations in reachable modules
//!   are NEVER flagged as dead code (proof libraries exist to export theorems).
//! - Unreferenced `private def` / `private lemma` / `private theorem` /
//!   `private abbrev` declarations ARE flagged as dead code.
//! - Orphan `.lean` modules (neither a Lake package root nor transitively
//!   imported from a package root in a multi-file workspace) ARE flagged as dead.

use super::mentions::{self, Text};
use super::project::{is_copied, is_generated, Language, Package, Report, Strings};
use super::{Definition, Kind, Reference, SourceFile, Target};
use crate::services::lean_workspace::{LeanPackage, LeanWorkspace};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

/// Analyze every `.lean` file in the project around `path`.
pub(crate) fn analyze(path: &Path) -> Report {
    super::project::analyze(path, &Lean)
}

struct Lean;

impl Language for Lean {
    fn manifest_in(&self, dir: &Path) -> Option<PathBuf> {
        let lean = dir.join("lakefile.lean");
        if lean.is_file() {
            return Some(lean);
        }
        let toml = dir.join("lakefile.toml");
        if toml.is_file() {
            return Some(toml);
        }
        let tc = dir.join("lean-toolchain");
        tc.is_file().then_some(tc)
    }

    fn is_source(&self, path: &Path) -> bool {
        path.extension().is_some_and(|e| e == "lean")
            && path.file_name().is_none_or(|n| n != "lakefile.lean")
    }

    fn bases_know_subclasses(&self) -> bool {
        false
    }

    fn skipped(&self) -> &'static [&'static str] {
        &[".lake", "lake-packages", "build", "target", "node_modules"]
    }

    fn text_kind(&self, path: &Path) -> Option<Text> {
        mentions::kind_of(path)
    }

    fn read(&self, root: &Path, path: &Path) -> Option<(SourceFile, Strings)> {
        read_lean_source(root, path)
    }

    fn judge(&self, root: &Path, files: &mut [SourceFile], strings: &[Strings]) -> Vec<Package> {
        judge_lean(root, files, strings)
    }
}

fn module_name_of(relative: &Path) -> String {
    relative
        .with_extension("")
        .iter()
        .filter_map(|p| p.to_str())
        .collect::<Vec<_>>()
        .join(".")
}

fn is_lean_test(relative: &Path) -> bool {
    relative.iter().filter_map(|p| p.to_str()).any(|seg| {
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

fn strip_leading_attrs(mut s: &str) -> &str {
    while s.starts_with("@[") {
        let Some(close) = find_matching_bracket(&s[1..]) else {
            break;
        };
        s = s[close + 2..].trim_start();
    }
    s
}

fn strip_one_modifier(rest: &str) -> Option<(bool, &str)> {
    if let Some(after) = rest.strip_prefix("private ") {
        return Some((true, after.trim_start()));
    }
    const OTHER_MODS: &[&str] = &[
        "protected ",
        "public ",
        "meta ",
        "noncomputable ",
        "partial ",
        "unsafe ",
        "scoped ",
        "local ",
    ];
    OTHER_MODS
        .iter()
        .find_map(|p| rest.strip_prefix(p))
        .map(|after| (false, after.trim_start()))
}

struct DeclHeader {
    name: String,
    is_private: bool,
    is_implicit_hook: bool,
    kind: Kind,
}

fn attr_body_is_implicit_hook(body: &str) -> bool {
    ["simp", "csimp", "ext", "instance", "aesop", "norm_cast"]
        .iter()
        .any(|kw| body.contains(kw))
}

fn has_implicit_attr(mut rest: &str) -> bool {
    while rest.starts_with("@[") {
        match find_matching_bracket(&rest[1..]) {
            Some(close) => {
                if attr_body_is_implicit_hook(&rest[2..close + 1]) {
                    return true;
                }
                rest = rest[close + 2..].trim_start();
            }
            None => return attr_body_is_implicit_hook(&rest[2..]),
        }
    }
    false
}

fn extract_decl_keyword(rest: &str) -> Option<(&'static str, Kind)> {
    const KEYWORDS: &[(&str, Kind)] = &[
        ("class inductive ", Kind::Class),
        ("theorem ", Kind::Function),
        ("lemma ", Kind::Function),
        ("def ", Kind::Function),
        ("abbrev ", Kind::Function),
        ("structure ", Kind::Class),
        ("inductive ", Kind::Class),
        ("class ", Kind::Class),
        ("instance ", Kind::Function),
        ("opaque ", Kind::Function),
        ("axiom ", Kind::Function),
    ];
    KEYWORDS
        .iter()
        .copied()
        .find(|(kw, _)| rest.starts_with(kw))
}

fn strip_scoped_in_prefix(mut s: &str) -> &str {
    loop {
        if (s.starts_with("open ") || s.starts_with("set_option ")) && s.contains(" in ") {
            if let Some((_, after)) = s.split_once(" in ") {
                s = after.trim_start();
                continue;
            }
        }
        return s;
    }
}

fn parse_decl_header(trimmed: &str) -> Option<DeclHeader> {
    let base = strip_scoped_in_prefix(trimmed);
    let inline_hook = has_implicit_attr(base);
    let mut rest = strip_leading_attrs(base);
    let mut is_private = false;
    while let Some((priv_flag, next)) = strip_one_modifier(rest) {
        is_private |= priv_flag;
        rest = next;
    }
    let (kw, kind) = extract_decl_keyword(rest)?;
    let after = rest[kw.len()..].trim_start();
    let raw_name = after
        .split(|c: char| c.is_whitespace() || matches!(c, ':' | '(' | '{' | '[' | '<'))
        .next()
        .unwrap_or("");
    let clean = raw_name.trim_end_matches('.');
    let short_name = clean
        .rsplit('.')
        .next()
        .unwrap_or(clean)
        .trim_matches(['«', '»']);
    (!short_name.is_empty()).then(|| DeclHeader {
        name: short_name.to_string(),
        is_private,
        is_implicit_hook: inline_hook || kw == "instance ",
        kind,
    })
}

fn strip_attrs_and_modifiers(trimmed: &str) -> &str {
    let mut rest = strip_leading_attrs(trimmed);
    while let Some((_, next)) = strip_one_modifier(rest) {
        rest = next;
    }
    rest
}

fn is_scoped_open_expr(rest: &str) -> bool {
    (rest.starts_with("open ") || rest.starts_with("set_option "))
        && (rest.ends_with(" in") || rest.contains(" in "))
}

fn is_scope_reset_line(trimmed: &str) -> bool {
    if trimmed.starts_with("@[") {
        return true;
    }
    let rest = strip_attrs_and_modifiers(strip_scoped_in_prefix(trimmed));
    if is_scoped_open_expr(rest) {
        return false;
    }
    if matches!(
        rest,
        "end" | "mutual" | "section" | "instance" | "initialize" | "builtin_initialize"
    ) {
        return true;
    }
    const RESETS: &[&str] = &[
        "end ",
        "instance.",
        "namespace ",
        "section ",
        "open ",
        "variable ",
        "universe ",
        "example",
        "instance ",
        "instance:",
        "attribute ",
        "set_option ",
        "initialize ",
        "builtin_initialize ",
        "infix",
        "prefix",
        "postfix",
        "notation",
        "macro",
        "elab",
        "deriving ",
        "export ",
        "#",
    ];
    RESETS.iter().any(|p| rest.starts_with(p))
}

fn parse_lean_import(trimmed: &str) -> Option<&str> {
    let mut iter = trimmed.split_whitespace().peekable();
    while iter.peek().is_some_and(|t| matches!(*t, "public" | "meta")) {
        iter.next();
    }
    if iter.next()? != "import" {
        return None;
    }
    let next = iter.next()?;
    if next == "all" {
        iter.next()
    } else {
        Some(next)
    }
}

fn push_guillemet_refs(
    line: &str,
    def_idx: Option<usize>,
    skip_name: Option<&str>,
    out: &mut Vec<Reference>,
) {
    let mut rest = line;
    while let Some(open) = rest.find('«') {
        let after = &rest[open + '«'.len_utf8()..];
        let Some(close) = after.find('»') else {
            break;
        };
        let name = &after[..close];
        if !name.is_empty() && skip_name != Some(name) {
            out.push(Reference {
                by: def_idx,
                to: Target::Name(name.to_string()),
            });
        }
        rest = &after[close + '»'.len_utf8()..];
    }
}

fn extract_ident_refs(
    line: &str,
    def_idx: Option<usize>,
    skip_name: Option<&str>,
    out: &mut Vec<Reference>,
) {
    push_guillemet_refs(line, def_idx, skip_name, out);
    for raw in line.split(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '\'' | '?' | '!')) {
        let tok = raw.trim_start_matches(['!', '?']);
        if tok.is_empty() || tok.starts_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        if skip_name == Some(tok) {
            continue;
        }
        out.push(Reference {
            by: def_idx,
            to: Target::Name(tok.to_string()),
        });
    }
}

fn push_lean_decl(
    file: &mut SourceFile,
    header: DeclHeader,
    line_no: usize,
    trimmed: &str,
    current_def: &mut Option<usize>,
) {
    if let Some(prev) = *current_def {
        file.definitions[prev].end_line =
            line_no.saturating_sub(1).max(file.definitions[prev].line);
    }
    let def_idx = file.definitions.len();
    let name_clone = header.name.clone();
    file.definitions.push(Definition {
        kind: header.kind,
        name: header.name,
        line: line_no,
        end_line: line_no,
        parent: None,
        bases: Vec::new(),
        public: !header.is_private || header.is_implicit_hook,
        hook: None,
        implicit: false,
        picks_methods: None,
        unwritten: false,
    });
    *current_def = Some(def_idx);
    extract_ident_refs(
        trimmed,
        Some(def_idx),
        Some(&name_clone),
        &mut file.references,
    );
}

fn leading_indent(raw_line: &str) -> usize {
    raw_line.len() - raw_line.trim_start().len()
}

fn is_value_bearing_top_level(trimmed: &str) -> bool {
    let rest = strip_attrs_and_modifiers(strip_scoped_in_prefix(trimmed));
    matches!(rest, "instance" | "initialize" | "builtin_initialize")
        || [
            "instance ",
            "instance:",
            "instance.",
            "example",
            "initialize ",
            "builtin_initialize ",
            "attribute ",
            "infix",
            "prefix",
            "postfix",
            "notation",
            "macro",
            "elab",
            "deriving ",
            "#eval",
            "#check",
            "#reduce",
            "#print",
        ]
        .iter()
        .any(|p| rest.starts_with(p))
}

struct LeanScanState {
    depth: i32,
    str_stack: Vec<(bool, usize)>,
    attr_depth: usize,
    pending_hook: bool,
    value_block_indent: Option<usize>,
    current_def: Option<(usize, usize)>,
}

fn is_interp_prefix(out: &str) -> bool {
    out.len() >= 2
        && out.ends_with('!')
        && out[..out.len() - 1]
            .chars()
            .last()
            .is_some_and(char::is_alphanumeric)
}

fn in_string_body(str_stack: &[(bool, usize)]) -> bool {
    str_stack.last().is_some_and(|&(_, braces)| braces == 0)
}

fn step_string_body_char(
    c: char,
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    str_stack: &mut Vec<(bool, usize)>,
    out: &mut String,
) {
    if c == '\\' {
        chars.next();
        return;
    }
    if c == '{' && str_stack.last().is_some_and(|&(interp, _)| interp) {
        if let Some((_, braces)) = str_stack.last_mut() {
            *braces = 1;
        }
        out.push(' ');
    } else if c == '"' {
        str_stack.pop();
    }
}

fn step_in_str_or_comment(
    c: char,
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    depth: &mut i32,
    str_stack: &mut Vec<(bool, usize)>,
    out: &mut String,
) -> bool {
    if in_string_body(str_stack) {
        step_string_body_char(c, chars, str_stack, out);
        return true;
    }
    if *depth > 0 {
        if c == '/' && chars.peek() == Some(&'-') {
            chars.next();
            *depth += 1;
        } else if c == '-' && chars.peek() == Some(&'/') {
            chars.next();
            *depth -= 1;
        }
        return true;
    }
    false
}

fn step_lean_line_with_str(
    line: &str,
    depth: &mut i32,
    str_stack: &mut Vec<(bool, usize)>,
) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if step_in_str_or_comment(c, &mut chars, depth, str_stack, &mut out) {
            continue;
        }
        if !step_lean_code_char(c, &mut chars, depth, str_stack, &mut out) {
            break;
        }
    }
    out
}

fn skip_char_lit_if_any(chars: &mut std::iter::Peekable<std::str::Chars<'_>>, out: &str) -> bool {
    if out
        .chars()
        .last()
        .is_some_and(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '\'' | '$'))
    {
        return false;
    }
    let mut probe = chars.clone();
    let Some(first) = probe.next() else {
        return false;
    };
    if first == '\\' && probe.next().is_some() && probe.next() == Some('\'') {
        *chars = probe;
        return true;
    }
    if first != '\'' && probe.next() == Some('\'') {
        *chars = probe;
        return true;
    }
    false
}

fn step_interp_brace(c: char, str_stack: &mut [(bool, usize)]) -> bool {
    let Some((_, braces)) = str_stack.last_mut() else {
        return false;
    };
    if *braces == 0 {
        return false;
    }
    if c == '{' {
        *braces += 1;
    } else if c == '}' {
        *braces -= 1;
        return *braces == 0;
    }
    false
}

fn step_lean_code_char(
    c: char,
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    depth: &mut i32,
    str_stack: &mut Vec<(bool, usize)>,
    out: &mut String,
) -> bool {
    if c == '-' && chars.peek() == Some(&'-') {
        return false;
    }
    if c == '/' && chars.peek() == Some(&'-') {
        chars.next();
        *depth += 1;
        return true;
    }
    if c == '\'' && skip_char_lit_if_any(chars, out) {
        out.push(' ');
        return true;
    }
    if c == '"' {
        str_stack.push((is_interp_prefix(out), 0));
        out.push(' ');
        return true;
    }
    if step_interp_brace(c, str_stack) {
        out.push(' ');
        return true;
    }
    out.push(c);
    true
}

fn update_attr_brackets(trimmed: &str, attr_depth: &mut usize) {
    for ch in trimmed.chars() {
        if ch == '[' {
            *attr_depth += 1;
        } else if ch == ']' {
            *attr_depth = attr_depth.saturating_sub(1);
        }
    }
}

fn update_pending_hook(raw_line: &str, trimmed: &str, st: &mut LeanScanState) {
    if st.attr_depth > 0 {
        if attr_body_is_implicit_hook(trimmed) {
            st.pending_hook = true;
        }
        update_attr_brackets(trimmed, &mut st.attr_depth);
        return;
    }
    if trimmed.starts_with("@[") {
        update_attr_brackets(trimmed, &mut st.attr_depth);
        if st.attr_depth > 0 || strip_leading_attrs(trimmed).is_empty() {
            st.pending_hook |= has_implicit_attr(trimmed);
        } else {
            st.pending_hook = false;
        }
        return;
    }
    if !raw_line.starts_with(char::is_whitespace) || is_scope_reset_line(trimmed) {
        st.pending_hook = false;
    }
}

fn try_start_lean_decl(
    trimmed: &str,
    indent: usize,
    line_no: usize,
    file: &mut SourceFile,
    st: &mut LeanScanState,
) -> bool {
    if st.attr_depth > 0 {
        return false;
    }
    let Some(mut header) = parse_decl_header(trimmed) else {
        return false;
    };
    header.is_implicit_hook |= std::mem::take(&mut st.pending_hook);
    st.value_block_indent = None;
    let mut prev_idx = st.current_def.map(|(i, _)| i);
    push_lean_decl(file, header, line_no, trimmed, &mut prev_idx);
    st.current_def = prev_idx.map(|i| (i, indent));
    true
}

fn update_value_block_state(trimmed: &str, indent: usize, st: &mut LeanScanState) {
    if is_value_bearing_top_level(trimmed) {
        st.value_block_indent = Some(indent);
    } else if st.value_block_indent.is_some_and(|vi| indent <= vi) && is_scope_reset_line(trimmed) {
        st.value_block_indent = None;
    }
}

fn record_lean_line_refs(
    trimmed: &str,
    indent: usize,
    line_no: usize,
    was_in_attr: bool,
    file: &mut SourceFile,
    st: &mut LeanScanState,
) {
    if st
        .current_def
        .is_some_and(|(_, def_indent)| indent <= def_indent)
        && is_scope_reset_line(trimmed)
    {
        st.current_def = None;
    }
    let cur_idx = st.current_def.map(|(i, _)| i);
    if cur_idx.is_none() {
        update_value_block_state(trimmed, indent, st);
    }
    let is_attr = was_in_attr || st.attr_depth > 0 || trimmed.starts_with("@[");
    if cur_idx.is_some() || st.value_block_indent.is_some() || is_attr {
        extract_ident_refs(trimmed, cur_idx, None, &mut file.references);
    }
    if let Some(cur) = cur_idx {
        file.definitions[cur].end_line = line_no;
    }
}

fn split_multiline_attr_close<'a>(trimmed: &'a str, attr_depth: &mut usize) -> (&'a str, &'a str) {
    for (idx, ch) in trimmed.char_indices() {
        if ch == '[' {
            *attr_depth += 1;
        } else if ch == ']' {
            *attr_depth = attr_depth.saturating_sub(1);
            if *attr_depth == 0 {
                return (&trimmed[..=idx], trimmed[idx + 1..].trim_start());
            }
        }
    }
    (trimmed, "")
}

fn process_lean_source_line(
    raw_line: &str,
    trimmed: &str,
    line_no: usize,
    file: &mut SourceFile,
    strings: &mut Strings,
    st: &mut LeanScanState,
) {
    if trimmed.is_empty() {
        return;
    }
    if let Some(mod_name) = parse_lean_import(trimmed) {
        strings.modules.push(mod_name.to_string());
        return;
    }
    let indent = leading_indent(raw_line);
    if st.attr_depth > 0 {
        let (attr_part, tail) = split_multiline_attr_close(trimmed, &mut st.attr_depth);
        if attr_body_is_implicit_hook(attr_part) {
            st.pending_hook = true;
        }
        extract_ident_refs(attr_part, None, None, &mut file.references);
        if !tail.is_empty() {
            process_lean_source_line(raw_line, tail, line_no, file, strings, st);
        }
        return;
    }
    if try_start_lean_decl(trimmed, indent, line_no, file, st) {
        return;
    }
    update_pending_hook(raw_line, trimmed, st);
    record_lean_line_refs(trimmed, indent, line_no, false, file, st);
}

fn read_lean_source(root: &Path, path: &Path) -> Option<(SourceFile, Strings)> {
    let bytes = std::fs::read(path).ok()?;
    let source = String::from_utf8_lossy(&bytes);
    let relative = path.strip_prefix(root).unwrap_or(path);
    let mut file = SourceFile {
        path: path.to_path_buf(),
        module: module_name_of(relative),
        is_test: is_lean_test(relative),
        reference_only: is_generated(&source) || is_copied(relative),
        hides_names: true,
        sealed: true,
        ..SourceFile::default()
    };
    let mut strings = Strings::default();
    let mut st = LeanScanState {
        depth: 0,
        str_stack: Vec::new(),
        attr_depth: 0,
        pending_hook: false,
        value_block_indent: None,
        current_def: None,
    };

    for (idx, raw_line) in source.lines().enumerate() {
        let code = step_lean_line_with_str(raw_line, &mut st.depth, &mut st.str_stack);
        process_lean_source_line(
            raw_line,
            code.trim(),
            idx + 1,
            &mut file,
            &mut strings,
            &mut st,
        );
    }
    Some((file, strings))
}

fn owning_pkg_index(path: &Path, ws: &LeanWorkspace) -> Option<usize> {
    ws.packages
        .iter()
        .enumerate()
        .filter(|(_, pkg)| path.starts_with(&pkg.dir))
        .max_by_key(|(_, pkg)| pkg.dir.components().count())
        .map(|(idx, _)| idx)
}

fn logical_module_for(path: &Path, root: &Path, pkg: Option<&LeanPackage>) -> String {
    if let Some(p) = pkg {
        let src_dirs = p.source_dirs();
        let best_base = src_dirs
            .iter()
            .filter(|d| path.starts_with(d))
            .max_by_key(|d| d.components().count())
            .map(PathBuf::as_path)
            .unwrap_or(&p.dir);
        let rel = path.strip_prefix(best_base).unwrap_or(path);
        return module_name_of(rel);
    }
    let rel = path.strip_prefix(root).unwrap_or(path);
    module_name_of(rel)
}

fn parse_dsl_root_rhs(s: &str) -> Option<String> {
    let after = s.strip_prefix("root")?.trim_start().strip_prefix(":=")?;
    let tok = after.trim_start().trim_start_matches('`');
    let name = tok
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '}' | ')'))
        .next()
        .unwrap_or("");
    (!name.is_empty()).then(|| name.to_string())
}

fn parse_dsl_exe_header(trimmed: &str) -> Option<(String, Option<String>)> {
    let clean = strip_leading_attrs(trimmed);
    let after = clean.strip_prefix("lean_exe ")?.trim_start();
    let raw_tok = after
        .split(|c: char| c.is_whitespace() || matches!(c, '{' | '('))
        .next()
        .unwrap_or("");
    let raw_name = raw_tok.trim_matches(['«', '»']);
    if raw_name.is_empty() {
        return None;
    }
    let rest = &after[raw_tok.len()..];
    let inline_root = rest
        .find("root")
        .and_then(|pos| parse_dsl_root_rhs(&rest[pos..]));
    Some((raw_name.to_string(), inline_root))
}

fn step_dsl_exe_line(line: &str, pending_exe: &mut Option<String>, roots: &mut Vec<String>) {
    let t = line.trim();
    if let Some((name, inline_root)) = parse_dsl_exe_header(t) {
        roots.extend(pending_exe.take());
        if let Some(r) = inline_root {
            roots.push(r);
        } else {
            *pending_exe = Some(name);
        }
        return;
    }
    if let Some(r) = parse_dsl_root_rhs(t) {
        roots.push(r);
        *pending_exe = None;
    } else if !line.starts_with(char::is_whitespace) && !t.is_empty() && !t.starts_with("--") {
        roots.extend(pending_exe.take());
    }
}

fn extra_dsl_exe_roots(text: &str) -> Vec<String> {
    let mut roots = Vec::new();
    let mut pending_exe: Option<String> = None;
    for line in text.lines() {
        step_dsl_exe_line(line, &mut pending_exe, &mut roots);
    }
    roots.extend(pending_exe);
    roots
}

fn extra_toml_globs(text: &str) -> (Vec<String>, Vec<String>) {
    let (mut exact, mut prefixes) = (Vec::new(), Vec::new());
    let Ok(val) = toml::from_str::<toml::Value>(text) else {
        return (exact, prefixes);
    };
    let Some(libs) = val.get("lean_lib").and_then(toml::Value::as_array) else {
        return (exact, prefixes);
    };
    for g in libs
        .iter()
        .filter_map(|l| l.get("globs").and_then(toml::Value::as_array))
        .flatten()
        .filter_map(toml::Value::as_str)
    {
        if let Some(base) = g.strip_suffix(".+") {
            exact.push(base.to_string());
            prefixes.push(format!("{base}."));
        } else if let Some(base) = g.strip_suffix(".*") {
            prefixes.push(format!("{base}."));
        } else if !g.is_empty() {
            exact.push(g.to_string());
        }
    }
    (exact, prefixes)
}

fn collect_dsl_glob_kind(
    text: &str,
    marker: &str,
    include_exact: bool,
    exact: &mut Vec<String>,
    prefixes: &mut Vec<String>,
) {
    let mut rest = text;
    while let Some(pos) = rest.find(marker) {
        rest = &rest[pos + marker.len()..];
        let tok = rest.trim_start().trim_start_matches('`');
        let name = tok
            .split(|c: char| c.is_whitespace() || matches!(c, ',' | ']' | '}' | ')'))
            .next()
            .unwrap_or("");
        if !name.is_empty() {
            if include_exact {
                exact.push(name.to_string());
            }
            prefixes.push(format!("{name}."));
        }
    }
}

fn extra_pkg_globs(pkg: Option<&LeanPackage>) -> (Vec<String>, Vec<String>) {
    let Some(p) = pkg else {
        return (Vec::new(), Vec::new());
    };
    let Ok(text) = std::fs::read_to_string(&p.manifest_path) else {
        return (Vec::new(), Vec::new());
    };
    if p.is_toml {
        return extra_toml_globs(&text);
    }
    let (mut exact, mut prefixes) = (Vec::new(), Vec::new());
    collect_dsl_glob_kind(&text, ".andSubmodules", true, &mut exact, &mut prefixes);
    collect_dsl_glob_kind(&text, ".submodules", false, &mut exact, &mut prefixes);
    (exact, prefixes)
}

fn extra_exe_roots(pkg: &LeanPackage) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(&pkg.manifest_path) else {
        return Vec::new();
    };
    if !pkg.is_toml {
        return extra_dsl_exe_roots(&text);
    }
    let Ok(val) = toml::from_str::<toml::Value>(&text) else {
        return Vec::new();
    };
    val.get("lean_exe")
        .and_then(toml::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|t| {
                    t.get("root")
                        .or_else(|| t.get("name"))
                        .and_then(toml::Value::as_str)
                })
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn declared_roots_for(pkg: Option<&LeanPackage>) -> (bool, HashSet<String>, Vec<String>) {
    let mut exact = HashSet::new();
    let mut glob_candidates = Vec::new();
    exact.insert("Main".to_string());
    let Some(p) = pkg else {
        return (false, exact, glob_candidates);
    };
    let exe_roots = extra_exe_roots(p);
    let has_targets = !p.lean_libs.is_empty() || !exe_roots.is_empty();
    for lib in &p.lean_libs {
        if lib.roots.is_empty() {
            exact.insert(lib.name.clone());
            glob_candidates.push(lib.name.clone());
        } else {
            for r in &lib.roots {
                exact.insert(r.clone());
                glob_candidates.push(r.clone());
            }
        }
    }
    exact.extend(exe_roots);
    (has_targets, exact, glob_candidates)
}

fn find_group_roots(
    group_indices: &[usize],
    logical_mods: &[String],
    pkg: Option<&LeanPackage>,
) -> Vec<usize> {
    if group_indices.len() <= 1 {
        return group_indices.to_vec();
    }
    let (has_libs, mut declared, glob_candidates) = declared_roots_for(pkg);
    let min_dots = group_indices
        .iter()
        .map(|&i| logical_mods[i].matches('.').count())
        .min()
        .unwrap_or(0);
    let present: HashSet<&str> = group_indices
        .iter()
        .map(|&i| logical_mods[i].as_str())
        .collect();
    let mut glob_prefixes: Vec<String> = glob_candidates
        .iter()
        .filter(|name| !present.contains(name.as_str()))
        .map(|name| format!("{name}."))
        .collect();
    let (extra_exact, extra_prefixes) = extra_pkg_globs(pkg);
    declared.extend(extra_exact);
    glob_prefixes.extend(extra_prefixes);
    group_indices
        .iter()
        .copied()
        .filter(|&i| {
            let m = &logical_mods[i];
            declared.contains(m)
                || (!has_libs && m.matches('.').count() == min_dots)
                || glob_prefixes.iter().any(|p| m.starts_with(p))
        })
        .collect()
}

fn enqueue_imported_files(
    imports: &[String],
    mod_to_indices: &HashMap<&str, Vec<usize>>,
    reachable: &mut HashSet<usize>,
    queue: &mut VecDeque<usize>,
) {
    for imp in imports {
        let Some(targets) = mod_to_indices.get(imp.as_str()) else {
            continue;
        };
        for &t in targets {
            if reachable.insert(t) {
                queue.push_back(t);
            }
        }
    }
}

fn reachable_from_roots(
    roots: Vec<usize>,
    logical_mods: &[String],
    strings: &[Strings],
) -> HashSet<usize> {
    let mut mod_to_indices: HashMap<&str, Vec<usize>> = HashMap::new();
    for (idx, m) in logical_mods.iter().enumerate() {
        mod_to_indices.entry(m.as_str()).or_default().push(idx);
    }
    let mut reachable = HashSet::new();
    let mut queue = VecDeque::new();
    for root_idx in roots {
        if reachable.insert(root_idx) {
            queue.push_back(root_idx);
        }
    }
    while let Some(cur) = queue.pop_front() {
        enqueue_imported_files(
            &strings[cur].modules,
            &mod_to_indices,
            &mut reachable,
            &mut queue,
        );
    }
    reachable
}

fn export_public_decls(file: &mut SourceFile) {
    let names = file
        .definitions
        .iter()
        .filter(|d| d.public)
        .map(|d| Target::Name(d.name.clone()));
    file.exports.extend(names);
}

fn judge_lean(root: &Path, files: &mut [SourceFile], strings: &[Strings]) -> Vec<Package> {
    let ws = LeanWorkspace::discover(root);
    let pkg_ids: Vec<Option<usize>> = files
        .iter()
        .map(|f| owning_pkg_index(&f.path, &ws))
        .collect();
    let logical_mods: Vec<String> = files
        .iter()
        .zip(&pkg_ids)
        .map(|(f, pid)| logical_module_for(&f.path, root, pid.map(|i| &ws.packages[i])))
        .collect();

    let groups: BTreeSet<Option<usize>> = pkg_ids.iter().copied().collect();
    let mut all_roots = Vec::new();
    for group in groups {
        let indices: Vec<usize> = pkg_ids
            .iter()
            .enumerate()
            .filter_map(|(i, &pid)| (pid == group).then_some(i))
            .collect();
        let pkg = group.map(|i| &ws.packages[i]);
        all_roots.extend(find_group_roots(&indices, &logical_mods, pkg));
    }
    let reachable = reachable_from_roots(all_roots, &logical_mods, strings);
    for (idx, file) in files.iter_mut().enumerate() {
        if reachable.contains(&idx) {
            export_public_decls(file);
        } else {
            file.references.retain(|r| r.by.is_some());
        }
    }

    let manifest = Lean
        .manifest_in(root)
        .unwrap_or_else(|| root.join("lakefile.toml"));
    vec![Package {
        manifest,
        program: false,
        listed: false,
        ..Package::default()
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn f_lean_12_exported_theorems_never_dead_private_unused_is_dead() {
        let dir = TempDir::new().expect("tempdir");
        std::fs::write(
            dir.path().join("lakefile.toml"),
            "name = \"proofs\"\n[[lean_lib]]\nname = \"Proofs\"\n",
        )
        .expect("toml");
        std::fs::write(
            dir.path().join("Proofs.lean"),
            "private lemma usedHelper : True := trivial\n\
             private lemma h₁ : True := trivial\n\
             private def myId.{u} {α : Type u} (a : α) : α := a\n\
             private lemma usedByInst : Nat := 42\n\
             private lemma unusedHelper : True := trivial\n\
             instance : Inhabited Nat := ⟨usedByInst⟩\n\
             theorem mainExport : True := by\n\
               have _ := h₁\n\
               have _ := myId 0\n\
               exact usedHelper\n",
        )
        .expect("lean");

        let report = analyze(dir.path());
        let dead_names: Vec<&str> = report.dead.iter().map(|f| f.name.as_str()).collect();
        assert!(
            dead_names.contains(&"unusedHelper"),
            "unreferenced private lemma must be flagged dead: {dead_names:?}"
        );
        for live in ["usedHelper", "h₁", "myId", "usedByInst", "mainExport"] {
            assert!(
                !dead_names.contains(&live),
                "live declaration `{live}` must not be flagged dead: {dead_names:?}"
            );
        }
    }

    #[test]
    fn f_lean_12_orphan_modules_including_lib_subdir_and_top_level_flagged_dead() {
        let dir = TempDir::new().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("Proofs")).expect("mkdir");
        std::fs::create_dir_all(dir.path().join("Sub")).expect("mkdir");
        std::fs::create_dir_all(dir.path().join("Data")).expect("mkdir");
        std::fs::write(
            dir.path().join("lakefile.toml"),
            "name = \"proofs\"\n[[lean_lib]]\nname = \"Proofs\"\n",
        )
        .expect("toml");
        std::fs::write(
            dir.path().join("Proofs.lean"),
            "import Mathlib.Data.Basic\n\
             theorem rootThm : True := trivial\n",
        )
        .expect("root");
        std::fs::write(
            dir.path().join("Proofs/Orphan.lean"),
            "theorem libSubOrphan : True := trivial\n",
        )
        .expect("lib orphan");
        std::fs::write(
            dir.path().join("Orphan.lean"),
            "theorem topOrphan : True := trivial\n",
        )
        .expect("top orphan");
        std::fs::write(
            dir.path().join("Sub/A.lean"),
            "import Sub.B\ntheorem orphanA : True := trivial\n",
        )
        .expect("orphan a");
        std::fs::write(
            dir.path().join("Sub/B.lean"),
            "theorem orphanB : True := trivial\n",
        )
        .expect("orphan b");
        std::fs::write(
            dir.path().join("Data/Basic.lean"),
            "theorem suffixOrphan : True := trivial\n",
        )
        .expect("suffix orphan");

        let report = analyze(dir.path());
        let dead_names: Vec<&str> = report.dead.iter().map(|f| f.name.as_str()).collect();
        for dead in [
            "libSubOrphan",
            "topOrphan",
            "orphanA",
            "orphanB",
            "suffixOrphan",
        ] {
            assert!(
                dead_names.contains(&dead),
                "orphan `{dead}` must be flagged dead: {dead_names:?}"
            );
        }
        assert!(
            !dead_names.contains(&"rootThm"),
            "root exported theorem must NEVER be flagged dead: {dead_names:?}"
        );
    }

    #[test]
    fn f_lean_12_srcdir_and_embedded_contracts_lean_roots_never_dead() {
        let dir = TempDir::new().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("src")).expect("mkdir");
        std::fs::write(
            dir.path().join("lakefile.toml"),
            "name = \"proofs\"\nsrcDir = \"src\"\n[[lean_lib]]\nname = \"Proofs\"\n",
        )
        .expect("toml");
        std::fs::write(
            dir.path().join("src/Proofs.lean"),
            "theorem srcRootThm : True := trivial\n",
        )
        .expect("root");
        std::fs::write(
            dir.path().join("src/Orphan.lean"),
            "theorem srcOrphanThm : True := trivial\n",
        )
        .expect("orphan");

        let report = analyze(dir.path());
        let dead_names: Vec<&str> = report.dead.iter().map(|f| f.name.as_str()).collect();
        assert!(!dead_names.contains(&"srcRootThm"));
        assert!(dead_names.contains(&"srcOrphanThm"));
    }

    #[test]
    fn f_lean_12_multiline_attrs_dsl_exe_open_in_guillemet_and_orphan_ns() {
        let dir = TempDir::new().expect("tempdir");
        std::fs::write(
            dir.path().join("lakefile.lean"),
            "import Lake\nopen Lake DSL\npackage demo\nlean_lib Demo\n@[default_target] lean_exe DemoCli\n",
        )
        .expect("lakefile");
        std::fs::write(
            dir.path().join("Demo.lean"),
            "@[\n  simp,\n  ext\n]\nprivate lemma mySimp : True := trivial\n\
             private def «end» : Nat := 1\n\
             private def usedByOpenIn : Nat := 2\n\
             private def usedByMultiInst (n : Nat) : String := Nat.repr n\n\
             private def isQuote (c : Char) : Bool := c == '\"'\n\
             private def deadVar : Nat := 3\n\
             variable (deadVar : Nat)\n\
             instance : ToString Nat where\n  toString n := usedByMultiInst n\n\
             open Nat in theorem main : Bool := isQuote 'a' && (usedByOpenIn + «end» > 0)\n",
        )
        .expect("demo");
        std::fs::write(
            dir.path().join("DemoCli.lean"),
            "import Demo\ndef main : IO Unit := pure ()\n",
        )
        .expect("cli");
        std::fs::write(
            dir.path().join("Orphan.lean"),
            "structure Point where\n  x : Nat\nnamespace Point\ndef norm (p : Point) : Nat := p.x\nend Point\n",
        )
        .expect("orphan");

        let report = analyze(dir.path());
        let dead_names: Vec<&str> = report.dead.iter().map(|f| f.name.as_str()).collect();
        for live in [
            "mySimp",
            "end",
            "usedByOpenIn",
            "usedByMultiInst",
            "isQuote",
            "main",
        ] {
            assert!(
                !dead_names.contains(&live),
                "live `{live}` flagged dead: {dead_names:?}"
            );
        }
        for dead in ["deadVar", "Point", "norm"] {
            assert!(
                dead_names.contains(&dead),
                "dead `{dead}` missed: {dead_names:?}"
            );
        }
    }
}
