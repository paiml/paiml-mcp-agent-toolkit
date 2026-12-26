// Per-result source cap for `pmat query` (issue #2227).
// Included into formatters.rs -- do NOT add `use` imports or `#!` inner attributes here.

/// Default `--max-lines-per-result`: a result prints at most this many source lines.
pub(crate) const DEFAULT_MAX_LINES_PER_RESULT: usize = 60;

/// A result's source after the cap: the kept prefix, the source's line count, and
/// whether lines were dropped.
pub(crate) struct CappedSource<'a> {
    pub kept: &'a str,
    pub total_lines: usize,
    pub truncated: bool,
}

/// Keep the first `max_lines` lines of `source`; `0` means no cap.
pub(crate) fn cap_source(source: &str, max_lines: usize) -> CappedSource<'_> {
    let total_lines = source.lines().count();
    if max_lines == 0 || total_lines <= max_lines {
        return CappedSource { kept: source, total_lines, truncated: false };
    }
    let end: usize = source.split_inclusive('\n').take(max_lines).map(str::len).sum();
    CappedSource { kept: &source[..end], total_lines, truncated: true }
}

/// The text line that stands in for the dropped lines.
///
/// The file range is printed only when `source` is positively known to begin with
/// code, so that `start_line` is the line of its first row. A source whose first row
/// may be a comment (`//`, `--`, `/*`, `*`, `#`, `;`, `%`, `!`, doc comments),
/// an attribute, a decorator, a quote or any other non-code text does not say which
/// file line its first row is. The marker then gives the count alone rather than a
/// wrong range.
fn source_cap_marker(file_path: &str, source: &str, start_line: usize, max_lines: usize, total_lines: usize) -> String {
    let omitted = total_lines - max_lines;
    // Positive test: the first non-blank character is a letter or `_`. Every
    // comment, attribute, decorator and punctuation start fails it.
    let first_row_is_code = source
        .lines()
        .next()
        .and_then(|line| line.trim_start().chars().next())
        .is_some_and(|c| c.is_alphabetic() || c == '_');
    let tail = "use pmat query --max-lines-per-result 0 for the full body";
    if first_row_is_code {
        let first = start_line + max_lines;
        let last = start_line + total_lines - 1;
        format!("... {omitted} more lines ({file_path}:{first}-{last}); {tail}")
    } else {
        format!("... {omitted} more lines; {tail}")
    }
}

/// Write a result's `source` (capped) plus `source_truncated` and `source_total_lines`.
pub fn insert_capped_source(object: &mut serde_json::Value, source: &str, max_lines: usize) {
    let cut = cap_source(source, max_lines);
    object["source"] = serde_json::Value::String(cut.kept.to_string());
    object["source_truncated"] = serde_json::Value::Bool(cut.truncated);
    object["source_total_lines"] = serde_json::Value::from(cut.total_lines);
}

/// A result as `format_json` prints it, with its capped `source` and, only when the
/// result has source, `source_truncated` and `source_total_lines`.
///
/// Serialized as the struct, never through `serde_json::Value`: a `Value` widens
/// every f32 to f64 (`0.6666666` prints as `0.6666666269302368`), which changed the
/// text of every `pmat query --format json` result.
#[derive(serde::Serialize)]
struct CappedResultJson {
    #[serde(flatten)]
    result: QueryResult,
    #[serde(flatten)]
    coverage: Option<CoverageJson>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_truncated: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_total_lines: Option<usize>,
}

/// The coverage of a result. A function that nothing measured has no number: it had `0.0`, like one
/// that no test calls (GH-2721).
#[derive(serde::Serialize)]
struct CoverageJson {
    line_coverage_pct: f32,
    lines_covered: u32,
    lines_total: u32,
    missed_lines: u32,
    impact_score: f32,
}

fn coverage_json(r: &QueryResult) -> Option<CoverageJson> {
    let measured = !matches!(r.coverage_status.as_str(), "" | "no_data");
    measured.then_some(CoverageJson {
        line_coverage_pct: r.line_coverage_pct,
        lines_covered: r.lines_covered,
        lines_total: r.lines_total,
        missed_lines: r.missed_lines,
        impact_score: r.impact_score,
    })
}

/// `format_json` with the source cap applied (`0` = no cap).
pub fn format_json_capped(results: &[QueryResult], max_lines: usize) -> Result<String, String> {
    let mut rows = Vec::with_capacity(results.len());
    for r in results {
        let mut row = CappedResultJson { result: r.clone(), coverage: coverage_json(r), source_truncated: None, source_total_lines: None };
        if let Some(source) = &r.source {
            let cut = cap_source(source, max_lines);
            row.result.source = Some(cut.kept.to_string());
            row.source_truncated = Some(cut.truncated);
            row.source_total_lines = Some(cut.total_lines);
        }
        rows.push(row);
    }
    serde_json::to_string_pretty(&rows).map_err(|e| format!("JSON serialization failed: {e}"))
}

#[cfg(test)]
mod source_cap_tests {
    use super::*;

    fn result_with_source(source: Option<String>) -> QueryResult {
        QueryResult {
            function_name: "long_fn".to_string(),
            file_path: "src/test.rs".to_string(),
            signature: "fn long_fn()".to_string(),
            definition_type: "function".to_string(),
            doc_comment: None,
            start_line: 1,
            end_line: 200,
            language: "Rust".to_string(),
            tdg_score: 80.0,
            tdg_grade: "A".to_string(),
            complexity: 5,
            big_o: "O(1)".to_string(),
            satd_count: 0,
            loc: 200,
            relevance_score: 0.95,
            source,
            calls: Vec::new(),
            called_by: Vec::new(),
            pagerank: 0.0,
            in_degree: 0,
            out_degree: 0,
            commit_count: 0,
            churn_score: 0.0,
            clone_count: 0,
            duplication_score: 0.0,
            pattern_diversity: 0.0,
            fault_annotations: Vec::new(),
            line_coverage_pct: 0.0,
            lines_covered: 0,
            lines_total: 0,
            missed_lines: 0,
            impact_score: 0.0,
            coverage_status: String::new(),
            coverage_diff: 0.0,
            coverage_exclusion: Default::default(),
            coverage_excluded: false,
            cross_project_callers: 0,
            io_classification: String::new(),
            io_patterns: Vec::new(),
            suggested_module: String::new(),
            contract_level: None,
            contract_equation: None,
        }
    }

    fn body(lines: usize) -> String {
        (1..=lines).map(|i| format!("let v{i} = {i};\n")).collect()
    }

    #[test]
    fn text_cap_prints_exactly_40_lines_and_the_marker() {
        let r = result_with_source(Some(body(200)));
        let out = format_text_with_code_capped(&[r], None, 40);
        assert_eq!(out.matches("let v").count(), 40, "got:\n{out}");
        assert!(out.contains("let v40 = 40;"), "got:\n{out}");
        assert!(!out.contains("let v41 = 41;"), "got:\n{out}");
        assert!(
            out.contains("... 160 more lines (src/test.rs:41-200); use pmat query --max-lines-per-result 0"),
            "got:\n{out}"
        );
    }

    #[test]
    fn a_body_of_exactly_n_lines_has_no_marker_and_n_plus_one_has_one() {
        let five = body(5);
        let six = body(6);
        let exact = cap_source(&five, 5);
        assert!(!exact.truncated);
        assert_eq!(exact.total_lines, 5);
        assert_eq!(exact.kept, five);

        let over = cap_source(&six, 5);
        assert!(over.truncated);
        assert_eq!(over.total_lines, 6);
        assert_eq!(over.kept, five);

        let text_exact = format_text_with_code_capped(&[result_with_source(Some(body(5)))], None, 5);
        assert!(!text_exact.contains("more lines"), "got:\n{text_exact}");
        let text_over = format_text_with_code_capped(&[result_with_source(Some(body(6)))], None, 5);
        assert!(text_over.contains("... 1 more lines (src/test.rs:6-6)"), "got:\n{text_over}");
    }

    #[test]
    fn cap_zero_prints_every_line_and_no_marker() {
        let r = result_with_source(Some(body(200)));
        let out = format_text_with_code_capped(&[r], None, 0);
        assert_eq!(out.matches("let v").count(), 200, "got:\n{out}");
        assert!(!out.contains("more lines"), "got:\n{out}");
        let two_hundred = body(200);
        let cut = cap_source(&two_hundred, 0);
        assert!(!cut.truncated);
        assert_eq!(cut.kept.lines().count(), 200);
    }

    #[test]
    fn json_carries_source_truncated_and_source_total_lines() {
        let long = result_with_source(Some(body(200)));
        let v: serde_json::Value =
            serde_json::from_str(&format_json_capped(&[long], 40).expect("json")).expect("parse");
        assert_eq!(v[0]["source_truncated"], true);
        assert_eq!(v[0]["source_total_lines"], 200);
        assert_eq!(v[0]["source"].as_str().expect("source").lines().count(), 40);

        let short = result_with_source(Some(body(5)));
        let v: serde_json::Value =
            serde_json::from_str(&format_json_capped(&[short], 40).expect("json")).expect("parse");
        assert_eq!(v[0]["source_truncated"], false);
        assert_eq!(v[0]["source_total_lines"], 5);
    }

    #[test]
    fn json_cap_zero_keeps_the_whole_source() {
        let r = result_with_source(Some(body(200)));
        let v: serde_json::Value =
            serde_json::from_str(&format_json_capped(&[r], 0).expect("json")).expect("parse");
        assert_eq!(v[0]["source_truncated"], false);
        assert_eq!(v[0]["source"].as_str().expect("source").lines().count(), 200);
    }

    /// GH-2721: a function that nothing measured had `"line_coverage_pct": 0.0`.
    #[test]
    fn only_a_measured_function_has_coverage_numbers() {
        let row = |status: &str| {
            let mut r = result_with_source(None);
            r.coverage_status = status.to_string();
            let json = format_json(&[r]).expect("json");
            let rows: serde_json::Value = serde_json::from_str(&json).expect("parse");
            rows[0].clone()
        };
        assert_eq!(row("uncovered")["line_coverage_pct"], 0.0);
        assert_eq!(row("no_data")["coverage_status"], "no_data");
        for status in ["", "no_data"] {
            for key in ["line_coverage_pct", "lines_covered", "lines_total", "impact_score"] {
                assert!(row(status).get(key).is_none(), "{status}: {key}");
            }
        }
    }

    /// The printed line for one JSON key, without its comma.
    fn json_line(json: &str, key: &str) -> String {
        let prefix = format!("\"{key}\":");
        json.lines()
            .find(|l| l.trim_start().starts_with(&prefix))
            .expect("expected line for key in json")
            .trim_end_matches(',')
            .to_string()
    }

    /// f32 fields must print the same digits as master's `format_json`, which
    /// serializes the struct directly. A `to_value` round trip widens them to f64.
    #[test]
    fn f32_fields_print_the_same_text_as_the_struct() {
        let mut r = result_with_source(Some(body(200)));
        r.relevance_score = 0.6666666;
        r.pagerank = 0.18441688;
        r.pattern_diversity = 0.33333334;
        let reference = serde_json::to_string_pretty(&[&r]).expect("reference json");
        for cap in [0, 40] {
            let capped = format_json_capped(std::slice::from_ref(&r), cap).expect("capped json");
            for key in ["relevance_score", "pagerank", "pattern_diversity"] {
                assert_eq!(
                    json_line(&capped, key),
                    json_line(&reference, key),
                    "cap {cap}: {key} text changed"
                );
            }
        }
    }

    #[test]
    fn f32_fields_match_the_struct_for_a_result_without_source() {
        let mut r = result_with_source(None);
        r.relevance_score = 0.6666666;
        r.pagerank = 0.18441688;
        r.pattern_diversity = 0.33333334;
        let reference = serde_json::to_string_pretty(&[&r]).expect("reference json");
        let capped = format_json_capped(std::slice::from_ref(&r), 40).expect("capped json");
        for key in ["relevance_score", "pagerank", "pattern_diversity"] {
            assert_eq!(json_line(&capped, key), json_line(&reference, key), "{key} text changed");
        }
    }

    /// A source that starts with 5 doc lines (the `pub fn` is its 6th row) cut at 60
    /// omits 29 rows. Which file line the first row is cannot be read from `source`,
    /// so the marker gives the count alone; the old range was `66-94` (wrong).
    #[test]
    fn marker_gives_no_range_when_source_starts_with_doc_lines() {
        let mut body = String::new();
        for i in 1..=5 {
            body.push_str(&format!("/// doc {i}\n"));
        }
        body.push_str("pub fn long_fn() {\n");
        for i in 7..=88 {
            body.push_str(&format!("    let v{i} = {i};\n"));
        }
        body.push_str("}\n");
        assert_eq!(body.lines().count(), 89);
        let mut r = result_with_source(Some(body));
        r.start_line = 6;
        r.end_line = 89;
        let out = format_text_with_code_capped(&[r], None, 60);
        assert!(
            out.contains("... 29 more lines; use pmat query --max-lines-per-result 0 for the full body"),
            "got:\n{out}"
        );
        assert!(!out.contains("more lines (src/test.rs"), "got:\n{out}");
    }

    /// Doc lines and an attribute before the `fn` are part of `source` too: no range.
    #[test]
    fn marker_gives_no_range_when_source_starts_with_an_attribute() {
        let mut body = String::from("/// a\n/// b\n#[inline]\npub fn long_fn() {\n");
        for i in 5..=65 {
            body.push_str(&format!("    let v{i} = {i};\n"));
        }
        body.push_str("}\n");
        assert_eq!(body.lines().count(), 66);
        let mut r = result_with_source(Some(body));
        r.start_line = 4;
        r.end_line = 66;
        let out = format_text_with_code_capped(&[r], None, 60);
        assert!(
            out.contains("... 6 more lines; use pmat query --max-lines-per-result 0 for the full body"),
            "got:\n{out}"
        );
        assert!(!out.contains("more lines (src/test.rs"), "got:\n{out}");
    }

    /// A plain `//` comment is not a doc comment, but it is still not code: the
    /// first row (file line 1) is not `start_line` (2), so the marker gives no range.
    #[test]
    fn marker_gives_no_range_when_source_starts_with_a_double_slash_comment() {
        let mut body = String::from("// Foo does a thing.\nint foo(void) {\n");
        for i in 3..=69 {
            body.push_str(&format!("    let v{i} = {i};\n"));
        }
        body.push_str("}\n");
        assert_eq!(body.lines().count(), 70);
        let mut r = result_with_source(Some(body));
        r.start_line = 2;
        r.end_line = 71;
        let out = format_text_with_code_capped(&[r], None, 60);
        assert!(
            out.contains("... 10 more lines; use pmat query --max-lines-per-result 0 for the full body"),
            "got:\n{out}"
        );
        assert!(!out.contains("more lines (src/test.rs"), "got:\n{out}");
    }

    /// A plain `--` comment (Lua, Haskell, SQL) is not code either: no range.
    #[test]
    fn marker_gives_no_range_when_source_starts_with_a_double_dash_comment() {
        let mut body = String::from("-- Foo does a thing.\nlocal function foo()\n");
        for i in 3..=69 {
            body.push_str(&format!("    local v{i} = {i}\n"));
        }
        body.push_str("end\n");
        assert_eq!(body.lines().count(), 70);
        let mut r = result_with_source(Some(body));
        r.start_line = 2;
        r.end_line = 71;
        let out = format_text_with_code_capped(&[r], None, 60);
        assert!(
            out.contains("... 10 more lines; use pmat query --max-lines-per-result 0 for the full body"),
            "got:\n{out}"
        );
        assert!(!out.contains("more lines (src/test.rs"), "got:\n{out}");
    }

    /// A source that starts at the `fn` line keeps the range: row 1 is `start_line`.
    #[test]
    fn marker_range_is_kept_when_source_starts_with_code() {
        let mut body = String::from("pub fn long_fn() {\n");
        for i in 2..=88 {
            body.push_str(&format!("    let v{i} = {i};\n"));
        }
        body.push_str("}\n");
        assert_eq!(body.lines().count(), 89);
        let mut r = result_with_source(Some(body));
        r.start_line = 6;
        r.end_line = 94;
        let out = format_text_with_code_capped(&[r], None, 60);
        assert!(
            out.contains("... 29 more lines (src/test.rs:66-94); use pmat query --max-lines-per-result 0"),
            "got:\n{out}"
        );
    }

    #[test]
    fn the_default_cap_is_60_lines() {
        assert_eq!(DEFAULT_MAX_LINES_PER_RESULT, 60);
    }
}
