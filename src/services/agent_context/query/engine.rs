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
        || file_name == "test.rs"
        || file_name.starts_with("test_")
        || file_name.ends_with(".test.ts")
        || file_name.ends_with(".spec.ts")
        || file_name.ends_with(".test.js")
        || file_name.ends_with(".spec.js")
}

/// Check leading attribute lines before the function declaration for test markers.
/// Stops at the first non-empty, non-comment, non-attribute line so string literals
/// inside a function body (e.g. `"#[test]"`) never cause false positives.
fn has_leading_test_attribute(text: &str) -> bool {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        if !trimmed.starts_with("#[") {
            break;
        }
        if trimmed == "#[test]"
            || trimmed.starts_with("#[test(")
            || trimmed.contains("::test]")
            || trimmed.contains("::test(")
            || trimmed.starts_with("#[cfg(test)]")
            || trimmed.starts_with("#[rstest")
        {
            return true;
        }
    }
    false
}

/// Check if function is a test (test_ prefix, test file path, or leading test attribute)
pub(super) fn is_test_function(func: &FunctionEntry) -> bool {
    func.function_name.starts_with("test_")
        || is_test_file_path(&func.file_path)
        || has_leading_test_attribute(&func.signature)
        || has_leading_test_attribute(&func.source)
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
