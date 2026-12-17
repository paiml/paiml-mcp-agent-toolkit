//! Output formatting, display, context printing.

use super::modes::{print_raw_match_context, run_raw_counts_for_merge, run_raw_files_for_merge};
use super::options::*;
use crate::cli::QueryOutputFormat;
use crate::services::agent_context::{
    format_coverage_summary, format_json_capped, format_markdown, format_text,
    format_text_with_code_capped, AgentContextIndex, QueryResult, RawSearchResult,
};
use crate::services::git_history::{CommitInfo, GitSearchResult};

// ── Main query output ───────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
pub(super) fn emit_query_output(
    results: &[QueryResult],
    raw_results: &[RawSearchResult],
    git_data: &GitData,
    query: &str,
    format: &QueryOutputFormat,
    include_source: bool,
    coverage: bool,
    files_with_matches: bool,
    count: bool,
    context_lines: Option<usize>,
    after_context: Option<usize>,
    before_context: Option<usize>,
    merge_ctx: &MergeContext,
    project_path: &std::path::Path,
    index: &AgentContextIndex,
    max_lines: usize,
) -> anyhow::Result<()> {
    if results.is_empty()
        && raw_results.is_empty()
        && git_data.as_ref().is_none_or(|(hits, _)| hits.is_empty())
    {
        eprintln!("No matching functions found for: {}", query);
        let ctx_requested = context_lines
            .or(after_context)
            .or(before_context)
            .unwrap_or(0)
            > 0;
        if let Some(empty) = zero_match_stdout(
            index,
            query,
            format,
            files_with_matches,
            count,
            ctx_requested,
        ) {
            println!("{}", empty);
        }
        return Ok(());
    }

    if try_special_output_modes_merged(
        results,
        raw_results,
        files_with_matches,
        count,
        context_lines,
        after_context,
        before_context,
        merge_ctx,
        format,
    )? {
        return Ok(());
    }

    let highlight = if merge_ctx.is_regex_or_literal {
        Some((query, merge_ctx.literal))
    } else {
        None
    };
    print_query_output(
        results,
        format,
        include_source,
        coverage,
        git_data,
        project_path,
        index,
        highlight,
        max_lines,
    );
    print_raw_results(raw_results, format);
    Ok(())
}

/// Print raw file matches (non-indexed).
fn print_raw_results(raw_results: &[RawSearchResult], format: &QueryOutputFormat) {
    if raw_results.is_empty() {
        return;
    }
    if matches!(format, QueryOutputFormat::Json) {
        let json = serde_json::to_string_pretty(&raw_results).unwrap_or_default();
        eprintln!("\n{{\"raw_matches\": {}}}", json);
    } else {
        eprintln!(
            "\n{DIM}-- Raw file matches ({} non-indexed) --{RESET}",
            raw_results.len()
        );
        for r in raw_results {
            print_raw_match_context(
                &r.file_path,
                r.line_number,
                &r.line_content,
                &r.context_before,
                &r.context_after,
            );
        }
    }
}

/// What a zero-match run owes stdout. `--files-with-matches` and `--count` print
/// one machine-readable item per line (`| xargs cat`), so in text mode they get no
/// prose; every other mode announces the miss (#2225).
fn zero_match_stdout(
    index: &AgentContextIndex,
    query: &str,
    format: &QueryOutputFormat,
    files_with_matches: bool,
    count: bool,
    ctx_requested: bool,
) -> Option<String> {
    if (files_with_matches || count) && !matches!(format, QueryOutputFormat::Json) {
        return None;
    }
    empty_result_output(format, ctx_requested, query, &index_summary_line(index))
}

/// One line describing the index a zero-match run searched.
fn index_summary_line(index: &AgentContextIndex) -> String {
    let manifest = index.manifest();
    format!(
        "Index: {} functions, {}",
        manifest.function_count,
        manifest.freshness_suffix()
    )
}

/// The document stdout owes a zero-match run: the JSON payload for JSON output,
/// or, for every other format, `No matches for: <query>` and the index line so a
/// caller can tell "no match" from a crash (#2225). Callers that print one item
/// per line must not reach here; see [`zero_match_stdout`].
///
/// `--docs` is on by default and its JSON payload was moved to stderr so that
/// stdout carries exactly one parseable document. That left the zero-match
/// branch emitting nothing at all on stdout: an exit-0 `pmat query --format
/// json` handed `jq` an empty stream while the only payload sat on stderr,
/// where a machine consumer never looks. The empty document has to keep the
/// shape the same flags produce when they DO match, hence the `-A/-B/-C`
/// envelope — every other JSON mode (plain, `--count`,
/// `--files-with-matches`) renders an array.
fn empty_result_output(
    format: &QueryOutputFormat,
    ctx_requested: bool,
    query: &str,
    index_line: &str,
) -> Option<String> {
    if !matches!(format, QueryOutputFormat::Json) {
        // #2225: a text-mode query with no hits must still say so on stdout, or a
        // caller cannot tell "no match" from a crash or truncated output.
        return Some(format!("No matches for: {query}\n{index_line}"));
    }
    if ctx_requested {
        let json = serde_json::json!({ "context_matches": [] });
        return Some(serde_json::to_string_pretty(&json).unwrap_or_default());
    }
    Some("[]".to_string())
}

#[cfg(test)]
#[path = "tint_honours_color_flag_tests.rs"]
mod tint_honours_color_flag_tests;

/// Colour code, or nothing when colour is off.
///
/// `--files-with-matches`, `--count` and `-A/-B/-C` wrote raw CYAN/YELLOW
/// escapes unconditionally, so redirecting them to a file produced a file full
/// of `\e[36m`. Everything these three modes print goes through here.
///
/// This delegates rather than testing `is_terminal()` itself, which is what it
/// used to do. That second, weaker rule ignored `--color` entirely: the flag is
/// translated into `NO_COLOR` / `CLICOLOR_FORCE` before it reaches here, so
/// `--color always` produced no colour at all the moment output was piped —
/// fixing the raw-escape leak had quietly made the flag unreachable for these
/// three modes. One implementation of "should this be coloured" for the whole
/// binary is the only version of this that stays fixed.
fn tint(code: crate::cli::colors::Sgr) -> crate::cli::colors::Sgr {
    crate::cli::colors::seq(code)
}

/// Returns Ok(true) if handled, Ok(false) for standard output.
#[allow(clippy::too_many_arguments)]
fn try_special_output_modes_merged(
    results: &[QueryResult],
    raw_results: &[RawSearchResult],
    files_with_matches: bool,
    count: bool,
    context_lines: Option<usize>,
    after_context: Option<usize>,
    before_context: Option<usize>,
    ctx: &MergeContext,
    format: &QueryOutputFormat,
) -> anyhow::Result<bool> {
    if files_with_matches {
        return handle_files_with_matches(results, raw_results, ctx, format);
    }
    if count {
        return handle_count_mode(results, ctx, format);
    }
    let ctx_after = context_lines.or(after_context).unwrap_or(0);
    let ctx_before = context_lines.or(before_context).unwrap_or(0);
    if ctx_after > 0 || ctx_before > 0 {
        // `--format json` used to be discarded on this path twice over: the
        // context blocks were printed as ANSI text, and the raw matches were
        // rendered with a hardcoded `QueryOutputFormat::Text`.
        print_context_lines(results, ctx.project_path, ctx_before, ctx_after, format);
        print_raw_results(raw_results, format);
        return Ok(true);
    }
    Ok(false)
}

fn handle_files_with_matches(
    results: &[QueryResult],
    raw_results: &[RawSearchResult],
    ctx: &MergeContext,
    format: &QueryOutputFormat,
) -> anyhow::Result<bool> {
    let mut seen = std::collections::HashSet::new();
    for r in results {
        seen.insert(r.file_path.clone());
    }
    for r in raw_results {
        seen.insert(r.file_path.clone());
    }
    if ctx.is_regex_or_literal {
        let raw_files = run_raw_files_for_merge(
            ctx.query,
            ctx.literal,
            ctx.ignore_case,
            ctx.language,
            ctx.exclude_file,
            ctx.exclude,
            ctx.project_path,
        );
        for f in raw_files {
            seen.insert(f);
        }
    }
    let mut sorted: Vec<String> = seen.into_iter().collect();
    sorted.sort();
    println!("{}", render_files_with_matches(&sorted, format)?);
    Ok(true)
}

/// `--files-with-matches` in the declared format.
pub(super) fn render_files_with_matches(
    files: &[String],
    format: &QueryOutputFormat,
) -> anyhow::Result<String> {
    if matches!(format, QueryOutputFormat::Json) {
        return Ok(serde_json::to_string_pretty(files)?);
    }
    Ok(files
        .iter()
        .map(|f| format!("{}{}{}", tint(CYAN), f, tint(RESET)))
        .collect::<Vec<_>>()
        .join("\n"))
}

fn handle_count_mode(
    results: &[QueryResult],
    ctx: &MergeContext,
    format: &QueryOutputFormat,
) -> anyhow::Result<bool> {
    let mut file_counts: std::collections::BTreeMap<String, usize> =
        std::collections::BTreeMap::new();
    for r in results {
        *file_counts.entry(r.file_path.clone()).or_insert(0) += 1;
    }
    if ctx.is_regex_or_literal {
        let raw_counts = run_raw_counts_for_merge(
            ctx.query,
            ctx.literal,
            ctx.ignore_case,
            ctx.language,
            ctx.exclude_file,
            ctx.exclude,
            ctx.project_path,
        );
        for c in raw_counts {
            let entry = file_counts.entry(c.file_path).or_insert(0);
            *entry = (*entry).max(c.count);
        }
    }
    println!("{}", render_counts(&file_counts, format)?);
    Ok(true)
}

/// `--count` in the declared format. `--format json` used to emit
/// `\e[36m<path>\e[0m:\e[33m1\e[0m`, which is not JSON by any reading.
pub(super) fn render_counts(
    file_counts: &std::collections::BTreeMap<String, usize>,
    format: &QueryOutputFormat,
) -> anyhow::Result<String> {
    if matches!(format, QueryOutputFormat::Json) {
        let rows: Vec<serde_json::Value> = file_counts
            .iter()
            .map(|(file, count)| serde_json::json!({ "file": file, "count": count }))
            .collect();
        return Ok(serde_json::to_string_pretty(&rows)?);
    }
    Ok(file_counts
        .iter()
        .map(|(file, cnt)| {
            format!(
                "{}{}{}:{}{}{}",
                tint(CYAN),
                file,
                tint(RESET),
                tint(YELLOW),
                cnt,
                tint(RESET)
            )
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

/// The lines a context block covers, or `None` when the file could not be read.
fn context_block(
    r: &QueryResult,
    project_path: &std::path::Path,
    ctx_before: usize,
    ctx_after: usize,
) -> Option<(usize, usize, Vec<String>)> {
    let start = r.start_line.saturating_sub(ctx_before).max(1);
    let file_path = project_path.join(&r.file_path);
    let content = match std::fs::read_to_string(&file_path) {
        Ok(c) => c,
        Err(_) => {
            // Workspace paths (e.g. "trueno/src/...") are siblings, try parent dir
            let parent_path = project_path.join("..").join(&r.file_path);
            std::fs::read_to_string(&parent_path).ok()?
        }
    };
    let lines: Vec<&str> = content.lines().collect();
    let end = (r.end_line + ctx_after).min(lines.len());
    let body = lines
        .iter()
        .enumerate()
        .skip(start.saturating_sub(1))
        .take((end + 1).saturating_sub(start))
        .map(|(_, line)| (*line).to_string())
        .collect();
    Some((start, end, body))
}

fn print_context_for_result(
    r: &QueryResult,
    project_path: &std::path::Path,
    ctx_before: usize,
    ctx_after: usize,
) {
    let Some((start, end, body)) = context_block(r, project_path, ctx_before, ctx_after) else {
        return;
    };
    let pv_display = r
        .contract_level
        .as_deref()
        .map(|l| format!("  PV:{}{l}{}", tint(GREEN), tint(RESET)))
        .unwrap_or_default();
    println!(
        "{}{}{}{}:{}{}{}-{}{}{}  {}{}{}  TDG:{}{}{}{pv_display}",
        tint(BOLD),
        tint(CYAN),
        r.file_path,
        tint(RESET),
        tint(YELLOW),
        start,
        tint(RESET),
        tint(YELLOW),
        end,
        tint(RESET),
        tint(WHITE),
        r.function_name,
        tint(RESET),
        tint(GREEN),
        r.tdg_grade,
        tint(RESET)
    );
    for (offset, line) in body.iter().enumerate() {
        let line_num = start + offset;
        if line_num >= r.start_line && line_num <= r.end_line {
            println!("{}{:>4}{} {}", tint(GREEN), line_num, tint(RESET), line);
        } else {
            println!("{}{:>4} {}{}", tint(DIM), line_num, line, tint(RESET));
        }
    }
    println!();
}

/// Context blocks as JSON: one object per match, with the covered lines.
fn context_blocks_json(
    results: &[QueryResult],
    project_path: &std::path::Path,
    ctx_before: usize,
    ctx_after: usize,
) -> serde_json::Value {
    let blocks: Vec<serde_json::Value> = results
        .iter()
        .filter_map(|r| {
            let (start, end, body) = context_block(r, project_path, ctx_before, ctx_after)?;
            let lines: Vec<serde_json::Value> = body
                .iter()
                .enumerate()
                .map(|(offset, line)| {
                    let line_num = start + offset;
                    serde_json::json!({
                        "line_number": line_num,
                        "text": line,
                        "is_match": line_num >= r.start_line && line_num <= r.end_line,
                    })
                })
                .collect();
            Some(serde_json::json!({
                "file": r.file_path,
                "function": r.function_name,
                "tdg_grade": r.tdg_grade,
                "contract_level": r.contract_level,
                "start_line": start,
                "end_line": end,
                "lines": lines,
            }))
        })
        .collect();
    serde_json::json!({ "context_matches": blocks })
}

fn print_context_lines(
    results: &[QueryResult],
    project_path: &std::path::Path,
    ctx_before: usize,
    ctx_after: usize,
    format: &QueryOutputFormat,
) {
    if matches!(format, QueryOutputFormat::Json) {
        let json = context_blocks_json(results, project_path, ctx_before, ctx_after);
        println!(
            "{}",
            serde_json::to_string_pretty(&json).unwrap_or_default()
        );
        return;
    }
    for r in results {
        print_context_for_result(r, project_path, ctx_before, ctx_after);
    }
}

/// Print standard query output (text/json/markdown + coverage footer + git history)
#[allow(clippy::too_many_arguments)]
fn print_query_output(
    results: &[QueryResult],
    format: &QueryOutputFormat,
    code: bool,
    coverage: bool,
    git_data: &Option<(Vec<GitSearchResult>, Vec<CommitInfo>)>,
    project_path: &std::path::Path,
    index: &AgentContextIndex,
    highlight: Option<(&str, bool)>,
    max_lines: usize,
) {
    let output = match format {
        QueryOutputFormat::Text => {
            if code {
                format_text_with_code_capped(results, highlight, max_lines)
            } else {
                format_text(results)
            }
        }
        QueryOutputFormat::Json => {
            format_json_capped(results, max_lines).unwrap_or_else(|e| format!("Error: {}", e))
        }
        QueryOutputFormat::Markdown => format_markdown(results),
    };
    println!("{}", output);

    if coverage && !matches!(format, QueryOutputFormat::Json) {
        if let Some(summary) = format_coverage_summary(results) {
            // The last raw escape on the query path: `--color never` reached the
            // result body but not this one-line coverage footer.
            eprintln!("{}", crate::cli::colors::dim(&summary));
        }
    }

    print_git_history(git_data, format, project_path, index);
}

/// Whether `--git-history` text may share stdout with the result body.
/// `--format json` owns stdout (one parseable document), so there it goes to stderr.
fn git_history_goes_to_stdout(format: &QueryOutputFormat) -> bool {
    !matches!(format, QueryOutputFormat::Json)
}

/// Print the `--git-history` section after the result body. Under `--format json`
/// it goes to stderr, so stdout parses as the one JSON document.
fn print_git_history(
    git_data: &Option<(Vec<GitSearchResult>, Vec<CommitInfo>)>,
    format: &QueryOutputFormat,
    project_path: &std::path::Path,
    index: &AgentContextIndex,
) {
    let Some((git_hits, all_commits)) = git_data else {
        return;
    };
    if git_hits.is_empty() {
        return;
    }
    let git_output = super::git_history::format_git_history_colorized(
        git_hits,
        project_path,
        index,
        all_commits,
    );
    if git_history_goes_to_stdout(format) {
        println!("{}", git_output);
    } else {
        eprintln!("{}", git_output);
    }
}

#[cfg(test)]
mod declared_format_tests {
    use super::*;

    #[test]
    fn git_history_text_leaves_stdout_for_json() {
        assert!(!git_history_goes_to_stdout(&QueryOutputFormat::Json));
        assert!(git_history_goes_to_stdout(&QueryOutputFormat::Text));
        assert!(git_history_goes_to_stdout(&QueryOutputFormat::Markdown));
    }

    fn result_for(file: &str, start: usize, end: usize) -> QueryResult {
        serde_json::from_value(serde_json::json!({
            "file_path": file,
            "function_name": "f",
            "signature": "fn f()",
            "doc_comment": null,
            "start_line": start,
            "end_line": end,
            "language": "rust",
            "tdg_score": 90.0,
            "tdg_grade": "A",
            "complexity": 1,
            "big_o": "O(1)",
            "satd_count": 0,
            "loc": 3,
            "relevance_score": 1.0,
            "source": null
        }))
        .expect("QueryResult fixture")
    }

    /// `query --count --format json` emitted
    /// `\e[36m<path>\e[0m:\e[33m1\e[0m` — ANSI text, not JSON, and not even
    /// valid JSON to a `| jq` consumer.
    #[test]
    fn count_mode_honours_format_json() {
        let counts = std::collections::BTreeMap::from([
            ("src/a.rs".to_string(), 3usize),
            ("src/b.rs".to_string(), 1usize),
        ]);
        let rendered = render_counts(&counts, &QueryOutputFormat::Json).expect("render");
        assert!(
            !rendered.contains('\u{1b}'),
            "JSON must not carry ANSI escapes: {rendered:?}"
        );
        let value: serde_json::Value = serde_json::from_str(&rendered).expect("valid json");
        assert_eq!(value[0]["file"], "src/a.rs");
        assert_eq!(value[0]["count"], 3);
        assert_eq!(value[1]["count"], 1);
    }

    /// Same defect on `--files-with-matches`.
    #[test]
    fn files_with_matches_honours_format_json() {
        let files = vec!["src/a.rs".to_string(), "src/b.rs".to_string()];
        let rendered = render_files_with_matches(&files, &QueryOutputFormat::Json).expect("render");
        assert!(!rendered.contains('\u{1b}'), "{rendered:?}");
        let value: serde_json::Value = serde_json::from_str(&rendered).expect("valid json");
        assert_eq!(value, serde_json::json!(["src/a.rs", "src/b.rs"]));
    }

    /// ... and on `-A/-B/-C`, which additionally hardcoded
    /// `print_raw_results(.., &QueryOutputFormat::Text)`.
    #[test]
    fn context_mode_honours_format_json() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.rs"), "one\ntwo\nthree\nfour\n").expect("write");

        let results = vec![result_for("a.rs", 2, 2)];
        let value = context_blocks_json(&results, dir.path(), 1, 1);
        let rendered = serde_json::to_string(&value).expect("serialize");
        assert!(!rendered.contains('\u{1b}'), "{rendered:?}");

        let block = &value["context_matches"][0];
        assert_eq!(block["file"], "a.rs");
        assert_eq!(block["start_line"], 1);
        assert_eq!(block["end_line"], 3);
        assert_eq!(block["lines"][0]["text"], "one");
        assert_eq!(block["lines"][0]["is_match"], false);
        assert_eq!(block["lines"][1]["text"], "two");
        assert_eq!(block["lines"][1]["is_match"], true);
    }

    /// Text mode keeps its shape, minus the escapes when stdout is redirected —
    /// these modes wrote raw CYAN/YELLOW into files.
    #[test]
    fn text_mode_is_plain_when_stdout_is_not_a_terminal() {
        use std::io::IsTerminal;
        let files = vec!["src/a.rs".to_string()];
        let rendered = render_files_with_matches(&files, &QueryOutputFormat::Text).expect("render");
        if std::io::stdout().is_terminal() {
            assert!(rendered.contains("src/a.rs"));
        } else {
            assert_eq!(rendered, "src/a.rs");
        }
    }

    /// A text-mode query with no hits wrote nothing to stdout at all (the
    /// message went to stderr), so a caller could not tell "no match" from a
    /// crash or truncated output.
    #[test]
    fn text_zero_match_is_announced_on_stdout() {
        let stdout = empty_result_output(
            &QueryOutputFormat::Text,
            false,
            "frobnicate",
            "Index: 7 functions, built 2026-12-12T00:00:00Z",
        )
        .expect("text mode printed nothing on stdout");
        assert!(
            stdout.starts_with("No matches for: frobnicate"),
            "{stdout:?}"
        );
        assert!(stdout.contains("Index: 7 functions"), "{stdout:?}");
    }
}

#[cfg(test)]
mod zero_match_stdout_tests {
    use super::*;
    use crate::cli::handlers::query_handler::indexing::load_query_index;

    fn index() -> (tempfile::TempDir, AgentContextIndex) {
        let dir = tempfile::tempdir().expect("a temp dir for the test");
        std::fs::create_dir_all(dir.path().join("src")).expect("create src");
        std::fs::write(
            dir.path().join("src/lib.rs"),
            "pub fn alpha() -> u32 { 1 }\n",
        )
        .expect("write the fixture");
        let index = load_query_index(&dir.path().to_path_buf(), true, &[], true, 0)
            .expect("build the fixture index");
        (dir, index)
    }

    /// #2225: a plain text query with no hits says so on stdout.
    #[test]
    fn plain_text_miss_is_announced() {
        let (_dir, index) = index();
        let out = zero_match_stdout(&index, "zzz", &QueryOutputFormat::Text, false, false, false)
            .expect("text mode must announce the miss");
        assert!(out.starts_with("No matches for: zzz"), "{out:?}");
        assert!(out.contains("Index: 1 functions"), "{out:?}");
    }

    /// `pmat query <nohit> --files-with-matches | xargs -r cat` must get nothing.
    #[test]
    fn files_with_matches_miss_prints_nothing_in_text_mode() {
        let (_dir, index) = index();
        let out = zero_match_stdout(&index, "zzz", &QueryOutputFormat::Text, true, false, false);
        assert_eq!(out, None);
    }

    /// `--count` prints counts, not prose, in text mode.
    #[test]
    fn count_miss_prints_nothing_in_text_mode() {
        let (_dir, index) = index();
        let out = zero_match_stdout(&index, "zzz", &QueryOutputFormat::Text, false, true, false);
        assert_eq!(out, None);
    }

    /// JSON keeps its empty document in every mode.
    #[test]
    fn json_miss_keeps_the_empty_document() {
        let (_dir, index) = index();
        let out = zero_match_stdout(&index, "zzz", &QueryOutputFormat::Json, true, true, false);
        assert_eq!(out.as_deref(), Some("[]"));
    }
}

/// #2224: the history section must not reach stdout under `--format json`.
/// A child copy of this test binary prints, so the parent reads real streams.
#[cfg(test)]
mod history_stream_tests {
    use super::*;
    use crate::cli::handlers::query_handler::enrichments::fetch_git_data;
    use crate::cli::handlers::query_handler::indexing::load_query_index;
    use std::path::Path;
    use std::process::Command;

    const PROJECT_ENV: &str = "PMAT_TEST_HISTORY_PROJECT";
    const FORMAT_ENV: &str = "PMAT_TEST_HISTORY_FORMAT";
    const SUBJECT: &str = "zanzibar retry backoff";
    const SECTION: &str = "Git History (RRF-fused)";

    /// Child half. Does nothing unless the parent named a project.
    #[test]
    fn history_stream_child() {
        let Some(project) = std::env::var_os(PROJECT_ENV) else {
            return;
        };
        let project = std::path::PathBuf::from(project);
        let format = match std::env::var(FORMAT_ENV).as_deref() {
            Ok("json") => QueryOutputFormat::Json,
            _ => QueryOutputFormat::Text,
        };
        let index = load_query_index(&project, true, &[], true, 0).expect("build the index");
        let history =
            fetch_git_data(true, &project, SUBJECT, 10, &index, true).expect("search history");
        println!("\nBODY-BEGIN");
        print_query_output(
            &[],
            &format,
            false,
            false,
            &history,
            &project,
            &index,
            None,
            60,
        );
        println!("BODY-END");
    }

    fn run_git(project: &Path, home: &Path, args: &[&str]) {
        let out = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(project)
            .env("HOME", home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", home.join("gitconfig"))
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .output()
            .expect("spawn git");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {stderr}");
    }

    /// Returns what the child printed between the markers, and its stderr.
    fn run_child(project: &Path, home: &Path, format: &str) -> (String, String) {
        let (_, module) = module_path!()
            .split_once("::")
            .expect("crate-qualified path");
        let out = Command::new(std::env::current_exe().expect("test binary path"))
            .arg(format!("{module}::history_stream_child"))
            .args(["--exact", "--nocapture", "--test-threads=1"])
            .env(PROJECT_ENV, project)
            .env(FORMAT_ENV, format)
            .env("HOME", home)
            .env("XDG_CACHE_HOME", home.join("cache"))
            .env_remove("PMAT_QUERY_NO_REBUILD")
            .output()
            .expect("spawn the child test");
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(out.status.success(), "child failed: {stdout}\n{stderr}");
        let body = stdout
            .split_once("BODY-BEGIN\n")
            .and_then(|(_, rest)| rest.split_once("BODY-END"))
            .expect("the child printed both body markers")
            .0
            .to_string();
        (body, stderr)
    }

    #[test]
    fn json_stdout_stays_one_document_with_history() {
        let project = tempfile::tempdir().expect("project dir");
        let home = tempfile::tempdir().expect("home dir");
        let (project, home) = (project.path(), home.path());
        std::fs::create_dir_all(project.join("src")).expect("create src");
        run_git(project, home, &["init", "-q"]);
        for (file, text, subject) in [
            ("src/lib.rs", "pub fn alpha() {}\n", "add the library"),
            ("notes.md", "layout\n", "describe the layout"),
            ("retry.md", "retry\n", SUBJECT),
        ] {
            std::fs::write(project.join(file), text).expect("write the fixture");
            run_git(project, home, &["add", file]);
            run_git(project, home, &["commit", "-q", "-m", subject]);
        }

        let (body, stderr) = run_child(project, home, "json");
        let parsed = serde_json::from_str::<serde_json::Value>(&body);
        assert!(
            parsed.is_ok(),
            "stdout is not one JSON document ({parsed:?}): {body}"
        );
        assert!(stderr.contains(SECTION), "{stderr}");
        assert!(stderr.contains(SUBJECT), "{stderr}");

        // Control: text mode keeps the section on stdout, so there is history to print.
        let (body, _) = run_child(project, home, "text");
        assert!(body.contains(SECTION), "{body}");
        assert!(body.contains(SUBJECT), "{body}");
    }
}
