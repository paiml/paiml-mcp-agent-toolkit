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

/// True for the Rust attributes that mark a function as a test.
fn is_test_attribute_line(trimmed: &str) -> bool {
    trimmed == "#[test]"
        || trimmed.starts_with("#[test(")
        || trimmed.contains("::test]")
        || trimmed.contains("::test(")
        || trimmed.starts_with("#[cfg(test)]")
        || trimmed.starts_with("#[rstest")
}

/// Check the attribute lines attached to the definition starting at `start_line`
/// (1-indexed) for a test marker. Walks upward over attributes, doc comments and
/// blank lines and stops at the first other line, so a `"#[test]"` string literal
/// inside some other function's body never matches.
fn has_preceding_test_attribute(lines: &[String], start_line: usize) -> bool {
    let begin = start_line.saturating_sub(1).min(lines.len());
    // The chunk may begin at its first attribute line rather than at `fn`.
    // Only an attribute line counts here: `::test(` in a one-line production
    // body (`fn run() { suite::test(&cfg) }`) is code, not a test marker.
    if lines.get(begin).is_some_and(|l| {
        let t = l.trim();
        t.starts_with("#[") && is_test_attribute_line(t)
    }) {
        return true;
    }
    for line in lines[..begin].iter().rev() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        if !trimmed.starts_with("#[") {
            return false;
        }
        if is_test_attribute_line(trimmed) {
            return true;
        }
    }
    false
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
        ranked.retain(|(idx, _)| {
            let Some(func) = self.functions.get(*idx) else {
                return true;
            };
            let lines = files.entry(func.file_path.as_str()).or_insert_with(|| {
                std::fs::read_to_string(self.project_root.join(&func.file_path))
                    .ok()
                    .map(|c| c.lines().map(str::to_string).collect())
            });
            !lines
                .as_deref()
                .is_some_and(|l| has_preceding_test_attribute(l, func.start_line))
        });
    }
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
        assert!(!has_preceding_test_attribute(&src, 1));
        let src = lines("fn run() { suite::test] }\n");
        assert!(!has_preceding_test_attribute(&src, 1));
    }

    #[test]
    fn chunk_starting_at_its_attribute_line_is_still_a_test() {
        let src = lines("#[tokio::test]\nasync fn works() {}\n");
        assert!(has_preceding_test_attribute(&src, 1));
        let src = lines("#[test]\nfn works() {}\n");
        assert!(has_preceding_test_attribute(&src, 1));
    }

    #[test]
    fn attribute_above_the_definition_is_still_found() {
        let src = lines("#[test]\n/// doc\nfn works() {}\n");
        assert!(has_preceding_test_attribute(&src, 3));
    }
}
