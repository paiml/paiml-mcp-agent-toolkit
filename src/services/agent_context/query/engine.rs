#![cfg_attr(coverage_nightly, coverage(off))]

use super::types::{CaseSensitivity, QueryOptions, QueryResult, SearchMode};
use crate::services::agent_context::{AgentContextIndex, FunctionEntry};
use regex::Regex;
use std::collections::HashSet;

/// Check if a file path belongs to a test file or test directory.
pub(super) fn is_test_file_path(path: &str) -> bool {
    let normalized = path.replace('\\', "/");
    if normalized.starts_with("tests/") || normalized.contains("/tests/") {
        return true;
    }
    if normalized.contains("_tests.") || normalized.contains("_test.") {
        return true;
    }
    let file_name = normalized.rsplit('/').next().unwrap_or(&normalized);
    file_name == "tests.rs"
        || file_name.ends_with(".test.ts")
        || file_name.ends_with(".spec.ts")
        || file_name.ends_with(".test.js")
        || file_name.ends_with(".spec.js")
}

/// Upper bound on the lines one attribute block may span (upward walk and
/// forward scan), so a pathological file cannot make a query walk it whole.
const MAX_ATTRIBUTE_SPAN: usize = 64;

/// True for one complete Rust attribute (`#[...]`, whitespace collapsed) that
/// marks a function as a test.
fn is_test_attribute(attr: &str) -> bool {
    let Some(path) = attr.strip_prefix("#[") else {
        return false;
    };
    // The attribute path ends at `(`, `]`, `=` or whitespace.
    let end = path
        .find(|c: char| c == '(' || c == ']' || c == '=' || c.is_whitespace())
        .unwrap_or(path.len());
    let path = &path[..end];
    let last = path.rsplit("::").next().unwrap_or(path);
    last == "test" || last == "rstest" || attr.starts_with("#[cfg(test)]")
}

/// Bracket balance of a source line: `]` minus `[`, ignoring brackets inside
/// string literals. Positive means the line closes brackets opened above it.
fn bracket_balance(line: &str) -> i64 {
    let mut balance = 0i64;
    let mut in_str = false;
    let mut escaped = false;
    for c in line.chars() {
        if in_str {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_str = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '[' => balance -= 1,
            ']' => balance += 1,
            _ => {}
        }
    }
    balance
}

/// First line index of the attribute/comment block directly above `def`:
/// walks upward over blank lines, `//` comments and attributes, including
/// multi-line ones (a line that closes more brackets than it opens continues
/// the walk until the `#[` line that balances it).
fn attribute_block_start(lines: &[String], def: usize) -> usize {
    let mut start = def;
    let mut pending = 0i64;
    for i in (def.saturating_sub(MAX_ATTRIBUTE_SPAN)..def).rev() {
        let t = lines[i].trim();
        if pending > 0 {
            // An opening `#[attr(` line has a negative balance and closes the span.
            pending = (pending + bracket_balance(t)).max(0);
            start = i;
            continue;
        }
        if t.is_empty() || t.starts_with("//") {
            start = i;
            continue;
        }
        if t.starts_with("#[") {
            // A line that also holds a complete item (`#[test] fn a() {}`) is
            // that item's own line, not an attribute of the definition below.
            if !is_attribute_only_line(t) {
                break;
            }
            start = i;
            continue;
        }
        let balance = bracket_balance(t);
        if balance > 0 && t.ends_with(']') {
            // The closing line of a multi-line attribute.
            pending = balance;
            start = i;
            continue;
        }
        break;
    }
    start
}

/// Byte length of the attribute (`#[...]`) at the front of `rest`, or `None`
/// when its closing `]` is not in `rest` (it continues on a later line).
/// Brackets inside string literals do not count.
fn attribute_end(rest: &str) -> Option<usize> {
    let mut depth = 0i64;
    let mut in_str = false;
    let mut escaped = false;
    for (i, c) in rest.char_indices() {
        if in_str {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_str = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// True when the (trimmed) line, which starts with `#[`, holds only attributes
/// and an optional trailing `//` comment, or opens an attribute that continues
/// on the next line. False when a complete item follows its attributes on the
/// same line (`#[test] fn a() {}`).
fn is_attribute_only_line(line: &str) -> bool {
    let mut rest = line;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() || rest.starts_with("//") {
            return true;
        }
        if !rest.starts_with("#[") {
            return false;
        }
        match attribute_end(rest) {
            Some(end) => rest = &rest[end..],
            None => return true,
        }
    }
}

/// Scan the attributes at the front of `text`, in order, skipping whitespace
/// and `//` comments, and stop at the first token that is neither (the item).
/// Returns true if any of them is a test attribute.
fn leading_attributes_contain_test(text: &str) -> bool {
    let mut rest = text;
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix("//") {
            rest = after.split_once('\n').map_or("", |(_, r)| r);
            continue;
        }
        if !rest.starts_with("#[") {
            return false;
        }
        let Some(end) = attribute_end(rest) else {
            return false;
        };
        let attr: String = rest[..end].split_whitespace().collect::<Vec<_>>().join(" ");
        if is_test_attribute(&attr) {
            return true;
        }
        rest = &rest[end..];
    }
}

/// True if `line` declares `fn <name>` (word-bounded on both sides).
fn declares_fn(line: &str, name: &str) -> bool {
    let needle = format!("fn {name}");
    line.match_indices(&needle).any(|(i, _)| {
        let before_ok = i == 0
            || !line[..i]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_');
        let after_ok = !line[i + needle.len()..]
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == '_');
        before_ok && after_ok
    })
}

/// True if the definition on line `def` carries a test attribute: in the
/// attribute block above it or on its own line.
fn definition_is_test(lines: &[String], def: usize) -> bool {
    let start = attribute_block_start(lines, def);
    leading_attributes_contain_test(&lines[start..=def].join("\n"))
}

/// Check whether the definition of `name` (indexed at `start_line`, 1-indexed)
/// carries a test attribute in the file as it is now. The definition is
/// re-located by name (the index may be older than the file), then its
/// attribute block is read: single- or multi-line attributes above it, and any
/// on the definition's own line (`#[test] fn x() {}`). The upward walk stops at
/// the first line that is not part of an attribute or comment, so a `"#[test]"`
/// string literal in another function's body never matches.
///
/// `start_line` comes from the index, which may predate edits to the file, so
/// it is only a hint. One declaration of the name: that one. Several: the one
/// whose attribute block or declaration line holds the hint; when the hint
/// pins none (a stale index), the name is a test only if EVERY declaration is,
/// so a stale hint can never drop a production function that shares its name
/// with a test. `false` when the file no longer declares the function (the
/// caller keeps it).
fn has_preceding_test_attribute(lines: &[String], start_line: usize, name: &str) -> bool {
    let short = name.rsplit("::").next().unwrap_or(name);
    if short.is_empty() {
        return false;
    }
    let defs: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| declares_fn(l, short))
        .map(|(i, _)| i)
        .collect();
    let hint = start_line.saturating_sub(1);
    match defs.as_slice() {
        [] => false,
        [only] => definition_is_test(lines, *only),
        _ => defs
            .iter()
            .find(|&&d| (attribute_block_start(lines, d)..=d).contains(&hint))
            .map_or_else(
                || defs.iter().all(|&d| definition_is_test(lines, d)),
                |&d| definition_is_test(lines, d),
            ),
    }
}

/// Check if function is a test by name (`test_` prefix) or by test file path.
///
/// Attribute-marked tests (`#[test]`, `#[tokio::test]`, `#[rstest]`) are NOT
/// visible here: the indexed `source`/`signature` start at the declaration, not at
/// its attributes. They are resolved from the file on disk by
/// [`AgentContextIndex::retain_non_attribute_tests`].
pub(super) fn is_test_function(func: &FunctionEntry) -> bool {
    func.function_name.starts_with("test_") || is_test_file_path(&func.file_path)
}

impl AgentContextIndex {
    /// `exclude_tests` support for attribute-marked tests. Removes from `ranked`
    /// every function whose definition carries a test attribute in its source file.
    ///
    /// This is deliberately query-time and opt-in: the index itself keeps these
    /// functions, so `exclude_tests: false` (the default) and every CLI consumer of
    /// the index see exactly what they saw before. Each file is read once per call;
    /// an unreadable file keeps its functions.
    pub(super) fn retain_non_attribute_tests(&self, ranked: &mut Vec<(usize, f32)>) {
        let mut files: std::collections::HashMap<&str, Option<Vec<String>>> =
            std::collections::HashMap::new();
        // Merged sibling functions carry `<sibling-name>/<path>`; resolved lazily.
        let mut siblings: Option<Vec<(String, std::path::PathBuf)>> = None;
        ranked.retain(|(idx, _)| {
            let Some(func) = self.functions.get(*idx) else {
                return true;
            };
            let lines = files.entry(func.file_path.as_str()).or_insert_with(|| {
                let path = resolve_source_path(&self.project_root, &func.file_path, || {
                    siblings
                        .get_or_insert_with(|| sibling_roots(&self.project_root))
                        .clone()
                })?;
                std::fs::read_to_string(path)
                    .ok()
                    .map(|c| c.lines().map(str::to_string).collect())
            });
            !lines.as_deref().is_some_and(|l| {
                has_preceding_test_attribute(l, func.start_line, &func.function_name)
            })
        });
    }
}

/// `(sibling-name, sibling-root)` for every sibling `.pmat/workspace.toml`
/// merges into the index of `project_root` (the prefix `load_with_prefix` uses).
fn sibling_roots(project_root: &std::path::Path) -> Vec<(String, std::path::PathBuf)> {
    AgentContextIndex::discover_sibling_indexes(project_root)
        .into_iter()
        .filter_map(|(idx_path, name)| {
            // idx_path is `<root>/.pmat/context.idx`.
            let root = idx_path.parent()?.parent()?.to_path_buf();
            Some((name, root))
        })
        .collect()
}

/// The on-disk file behind an indexed `file_path`: under `project_root`, or,
/// for a merged sibling function (`<sibling-name>/<path>`), under that
/// sibling's root. `siblings` is called only when the first lookup misses.
fn resolve_source_path(
    project_root: &std::path::Path,
    file_path: &str,
    siblings: impl FnOnce() -> Vec<(String, std::path::PathBuf)>,
) -> Option<std::path::PathBuf> {
    let local = project_root.join(file_path);
    if local.is_file() {
        return Some(local);
    }
    siblings().into_iter().find_map(|(name, root)| {
        let rest = file_path.strip_prefix(&name)?.strip_prefix('/')?;
        let path = root.join(rest);
        path.is_file().then_some(path)
    })
}

/// Parse `file:` and `fn:` prefixes from a query string.
///
/// Extracts optional scope filters:
/// - `file:query.rs error handling` -> (Some("query.rs"), None, "error handling")
/// - `fn:handle_ auth` -> (None, Some("handle_"), "auth")
/// - `file:foo.rs fn:bar baz` -> (Some("foo.rs"), Some("bar"), "baz")
pub(super) fn parse_query_prefixes(query: &str) -> (Option<String>, Option<String>, String) {
    let mut file_filter = None;
    let mut fn_filter = None;
    let mut remaining_parts = Vec::new();

    for token in query.split_whitespace() {
        if let Some(pattern) = token.strip_prefix("file:") {
            if !pattern.is_empty() {
                file_filter = Some(pattern.to_string());
            }
        } else if let Some(pattern) = token.strip_prefix("fn:") {
            if !pattern.is_empty() {
                fn_filter = Some(pattern.to_string());
            }
        } else {
            remaining_parts.push(token);
        }
    }

    let remaining = remaining_parts.join(" ");
    (file_filter, fn_filter, remaining)
}

/// Simple glob matching: supports `*` and `**` patterns
pub(super) fn glob_matches(pattern: &str, path: &str) -> bool {
    if pattern.contains('*') {
        // Convert glob to regex: handle ** before * using placeholder to avoid
        // the second replace clobbering the .* from the first
        let regex_str = pattern
            .replace('.', "\\.")
            .replace("**/", "\x00GLOBSTAR\x00")
            .replace("**", "\x00GLOBSTAR2\x00")
            .replace('*', "[^/]*")
            .replace("\x00GLOBSTAR\x00", "(.*/)?")
            .replace("\x00GLOBSTAR2\x00", ".*");
        Regex::new(&format!("^{regex_str}$")).is_ok_and(|re| re.is_match(path))
    } else {
        path.contains(pattern)
    }
}

// --- impl AgentContextIndex: public query API ---
include!("engine_query.rs");

// --- impl AgentContextIndex: relevance scoring and filtering ---
include!("engine_scoring.rs");

// --- impl AgentContextIndex: regex and literal search modes ---
include!("engine_search.rs");

#[cfg(test)]
#[path = "path_pattern_glob_tests.rs"]
mod path_pattern_glob_tests;

#[cfg(test)]
mod preceding_test_attribute_tests {
    use super::has_preceding_test_attribute;

    fn lines(src: &str) -> Vec<String> {
        src.lines().map(str::to_string).collect()
    }

    #[test]
    fn production_one_liner_calling_a_test_path_is_not_an_attribute_test() {
        // `::test(` in CODE on the definition's own line is not an attribute.
        let src = lines("fn run() { suite::test(&cfg) }\n");
        assert!(!has_preceding_test_attribute(&src, 1, "run"));
        let src = lines("fn run() { suite::test] }\n");
        assert!(!has_preceding_test_attribute(&src, 1, "run"));
        // A "#[test]" string literal in the previous function's body is not ours.
        let src = lines("fn a() {\n    let s = \"#[test]\";\n}\nfn run() {}\n");
        assert!(!has_preceding_test_attribute(&src, 4, "run"));
    }

    #[test]
    fn chunk_starting_at_its_attribute_line_is_still_a_test() {
        let src = lines("#[tokio::test]\nasync fn works() {}\n");
        assert!(has_preceding_test_attribute(&src, 1, "works"));
        let src = lines("#[test]\nfn works() {}\n");
        assert!(has_preceding_test_attribute(&src, 1, "works"));
    }

    #[test]
    fn attribute_above_the_definition_is_still_found() {
        let src = lines("#[test]\n/// doc\nfn works() {}\n");
        assert!(has_preceding_test_attribute(&src, 3, "works"));
    }

    #[test]
    fn multi_line_attributes_do_not_hide_the_test_marker() {
        let src = lines(
            "#[tokio::test(flavor = \"multi_thread\",\n    worker_threads = 2)]\nasync fn mt() {}\n",
        );
        assert!(has_preceding_test_attribute(&src, 3, "mt"));
        let src = lines("#[test]\n#[should_panic(\n    expected = \"boom\"\n)]\nfn panics() {}\n");
        assert!(has_preceding_test_attribute(&src, 5, "panics"));
        // A multi-line NON-test attribute is still not a test.
        let src = lines("#[cfg_attr(\n    feature = \"x\",\n    derive(Debug)\n)]\nfn prod() {}\n");
        assert!(!has_preceding_test_attribute(&src, 5, "prod"));
    }

    #[test]
    fn same_line_and_commented_test_attributes_are_tests() {
        let src = lines("#[test] fn checks() { assert!(true) }\n");
        assert!(has_preceding_test_attribute(&src, 1, "checks"));
        let src = lines("#[tokio::test] async fn x() {}\n");
        assert!(has_preceding_test_attribute(&src, 1, "x"));
        let src = lines("#[test] // regression for X\nfn reg() {}\n");
        assert!(has_preceding_test_attribute(&src, 2, "reg"));
        // `#[testing]`-style lookalikes are not `#[test]`.
        let src = lines("#[testing_helper]\nfn prod() {}\n");
        assert!(!has_preceding_test_attribute(&src, 2, "prod"));
    }

    #[test]
    fn stale_start_line_is_relocated_to_the_named_definition() {
        // Indexed at line 1; two lines were inserted above since.
        let src = lines("fn added_a() {}\nfn added_b() {}\nfn prod() {}\n#[test]\nfn t() {}\n");
        // Stale line 4 now lands on `#[test]`, but `prod` is not a test.
        assert!(!has_preceding_test_attribute(&src, 4, "prod"));
        // Stale line 1 for `t` lands on production code; `t` is still a test.
        assert!(has_preceding_test_attribute(&src, 1, "t"));
        // A function that no longer exists in the file is kept.
        assert!(!has_preceding_test_attribute(&src, 4, "vanished"));
    }

    /// GH-2181 review: a line that STARTS with `#[` but also holds a complete
    /// item (`#[test] fn a() {}`) is that item's own line, not an attribute of the
    /// item below it. Walking over it made `prod` inherit `a`'s `#[test]`, so
    /// `exclude_tests: true` silently dropped a production function.
    #[test]
    fn same_line_attribute_and_item_above_is_not_part_of_the_attribute_block() {
        let src = lines("#[test] fn a() {}\nfn prod() {}\n");
        assert!(!has_preceding_test_attribute(&src, 2, "prod"));
        let src = lines("#[test] fn a() {}\n// note\n\nfn prod() {}\n");
        assert!(!has_preceding_test_attribute(&src, 4, "prod"));
        let src = lines("#[tokio::test] async fn a() {}\n#[inline]\nfn prod() {}\n");
        assert!(!has_preceding_test_attribute(&src, 3, "prod"));
        // The same-line test itself, and a real attribute line after it, still match.
        let src = lines("#[test] fn a() {}\n#[test]\nfn b() {}\n");
        assert!(has_preceding_test_attribute(&src, 1, "a"));
        assert!(has_preceding_test_attribute(&src, 3, "b"));
        // Several attributes on one line, test last, with a trailing comment.
        let src = lines("#[inline] #[test] // why\nfn c() {}\n");
        assert!(has_preceding_test_attribute(&src, 2, "c"));
    }

    /// GH-2181 review: with two declarations of one short name and a stale index
    /// hint that lands on neither, the nearest-line guess could pick the
    /// `#[test] fn setup` and drop the production `fn setup`. An ambiguous name
    /// is dropped only when EVERY declaration of it is a test.
    #[test]
    fn duplicate_names_with_a_stale_hint_never_drop_production() {
        let src =
            lines("#[test]\nfn setup() {}\nfn x1() {}\nfn x2() {}\nfn x3() {}\nfn setup() {}\n");
        // The index put production `setup` at line 3; it has since moved to 6.
        assert!(!has_preceding_test_attribute(&src, 3, "setup"));
        // A hint inside a declaration's own attribute block pins that declaration.
        assert!(has_preceding_test_attribute(&src, 1, "setup"));
        assert!(has_preceding_test_attribute(&src, 2, "setup"));
        assert!(!has_preceding_test_attribute(&src, 6, "setup"));
        // Every declaration a test: a stale hint still drops it.
        let src = lines("#[test]\nfn setup() {}\nfn x() {}\n#[test]\nfn setup() {}\n");
        assert!(has_preceding_test_attribute(&src, 3, "setup"));
    }

    #[test]
    fn merged_sibling_paths_resolve_under_the_sibling_root() {
        let ws = tempfile::tempdir().expect("tempdir");
        let main = ws.path().join("main_repo");
        let sib = ws.path().join("sib_repo");
        std::fs::create_dir_all(main.join(".pmat")).expect("mkdir main");
        std::fs::create_dir_all(sib.join(".pmat")).expect("mkdir sib/.pmat");
        std::fs::create_dir_all(sib.join("src")).expect("mkdir sib/src");
        std::fs::write(sib.join(".pmat/context.idx"), "").expect("sib marker");
        std::fs::write(sib.join("src/lib.rs"), "#[test]\nfn t() {}\n").expect("sib src");
        std::fs::write(
            main.join(".pmat/workspace.toml"),
            "siblings = [\"../sib_repo\"]\n",
        )
        .expect("workspace.toml");

        let roots = super::sibling_roots(&main);
        let path = super::resolve_source_path(&main, "sib_repo/src/lib.rs", || roots)
            .expect("sibling path must resolve under the sibling root");
        let src = lines(&std::fs::read_to_string(path).expect("read"));
        assert!(has_preceding_test_attribute(&src, 2, "t"));
        // A local hit never consults siblings.
        std::fs::write(main.join("a.rs"), "fn a() {}\n").expect("local");
        assert!(super::resolve_source_path(&main, "a.rs", || unreachable!()).is_some());
    }

    #[test]
    fn qualified_method_names_resolve_to_their_last_segment() {
        let src = lines("impl S {\n    #[test]\n    fn m() {}\n}\n");
        assert!(has_preceding_test_attribute(&src, 3, "S::m"));
    }
}
