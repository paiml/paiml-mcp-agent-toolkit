/// Handle the `pmat query` command
///
/// # Arguments
/// * `query` - Natural language query
/// * `limit` - Maximum number of results
/// * `min_grade` - Minimum TDG grade filter
/// * `max_complexity` - Maximum complexity filter
/// * `language` - Language filter
/// * `path_pattern` - File path pattern filter
/// * `project_path` - Project root to search
/// * `format` - Output format
/// * `include_source` - Include full source code
/// * `rebuild_index` - Force rebuild index
/// * `rank_by` - Ranking strategy (relevance, pagerank, centrality, indegree)
/// * `min_pagerank` - Minimum PageRank score filter
/// * `include_project` - Additional project paths to include in search
/// * `churn` - Enrich results with git churn data (commit count, volatility)
/// * `duplicates` - Enrich results with duplicate code detection
/// * `entropy` - Enrich results with entropy/pattern diversity metrics
/// * `faults` - Enrich results with batuta fault pattern annotations
/// * `definition_type` - Filter by definition type (fn, struct, enum, trait, type)
/// * `code` - Show source code inline (default: true, use --summary to disable)
/// * `git_history` - Include git commit history in search via RRF fusion
#[allow(clippy::too_many_arguments)]
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
pub async fn handle_query(
    query: String,
    limit: usize,
    min_grade: Option<String>,
    max_complexity: Option<u32>,
    language: Option<String>,
    path_pattern: Option<String>,
    files: Vec<String>,
    project_path: PathBuf,
    format: QueryOutputFormat,
    include_source: bool,
    rebuild_index: bool,
    exclude_tests: bool,
    rank_by: Option<String>,
    min_pagerank: Option<f32>,
    include_project: Vec<PathBuf>,
    churn: bool,
    duplicates: bool,
    entropy: bool,
    faults: bool,
    coverage: bool,
    uncovered_only: bool,
    coverage_diff: Option<PathBuf>,
    coverage_file: Option<PathBuf>,
    coverage_gaps: bool,
    include_excluded: bool,
    definition_type: Option<String>,
    code: bool,
    git_history: bool,
    regex: bool,
    literal: bool,
    search_mode: Option<String>,
    raw: bool,
    case_sensitive: bool,
    ignore_case: bool,
    exclude: Vec<String>,
    exclude_file: Vec<String>,
    files_with_matches: bool,
    count: bool,
    fail_on_empty: bool,
    after_context: Option<usize>,
    before_context: Option<usize>,
    context_lines: Option<usize>,
    ptx_flow: bool,
    ptx_diagnostics: bool,
    suggest_rename: bool,
    apply: bool,
    docs: bool,
    docs_only: bool,
    extract_candidates: bool,
    max_module_lines: usize,
    max_files: usize,
    max_lines_per_result: usize,
    quiet_flag: bool,
) -> anyhow::Result<()> {
    let modes = [coverage_gaps, extract_candidates, suggest_rename, ptx_flow, ptx_diagnostics];
    let has_mode = modes.contains(&true);
    check_query_text(&query, has_mode)?;

    // #2107: reject an unknown --language before any mode dispatches (coverage-gaps
    // and extract-candidates never reach the search wiring).
    validate_language_arg(&language)?;

    // #2572: under --strict-exits, refuse COULD_NOT_TELL (non-git directory,
    // recovered panic) with ExitCode::AnalysisError (5).
    crate::utils::verdict_hygiene::enforce_strict_exit(
        crate::utils::verdict_hygiene::strict_exits_enabled(),
        &crate::utils::verdict_hygiene::collect_could_not_tell(&project_path),
    )?;

    // GH-2229: `--quiet` (global) and the json format both silence status lines.
    let quiet = quiet_output(quiet_flag, &format);
    let mut profile = QueryProfile::new();

    // #2226: refused before `resolve_search_mode` rewrites `literal` (see helper).
    // #2382: `--git-history` results are not restricted to the named files, so
    // the combination is refused rather than counted as a hit.
    check_files_flag(
        &files,
        search_mode.as_deref(),
        has_mode || [raw, docs_only, regex, literal, git_history].contains(&true),
    )?;
    let doc_files = files.clone();

    // -- Issue #562: --search-mode {semantic,lexical,hybrid} --
    // `lexical` and `hybrid` desugar onto the existing engine paths so the
    // RRF blend (`hybrid`) and the no-embedding path (`lexical`) are both
    // teachable from one CLI without the `pmat semantic` config gate.
    let (regex, literal, is_search_mode_hybrid, _is_search_mode_lexical) =
        resolve_search_mode(search_mode.as_deref(), regex, literal);

    // -- Raw search mode (or --literal/--regex text fallback when no index exists, #2074) --
    let is_regex_or_literal = regex || literal;
    let may_scan = is_regex_or_literal && !rebuild_index;
    if raw || (may_scan && falls_back_to_raw(&format, &project_path, quiet)) {
        return handle_raw_search_mode(
            &query,
            limit,
            &format,
            quiet,
            literal,
            ignore_case,
            &language,
            &exclude_file,
            &exclude,
            files_with_matches,
            count,
            context_lines,
            after_context,
            before_context,
            &project_path,
            exclude_tests,
            fail_on_empty,
        );
    }

    // -- Docs-only mode: search documents, skip code index --
    if docs_only {
        return handle_docs_search(&query, limit, &project_path, &format, quiet, fail_on_empty);
    }

    // -- Load index --
    let mut index =
        load_query_index(&project_path, rebuild_index, &include_project, quiet, max_files)?;
    profile.phase("load_index");

    let is_ptx = ptx_flow || ptx_diagnostics;
    prepare_index_for_mode(&mut index, is_regex_or_literal, is_ptx, &rank_by);
    profile.phase("source_load");

    emit_index_stats(&index, quiet);

    if let Some(res) = dispatch_special_modes(
        coverage_gaps, extract_candidates, suggest_rename, ptx_flow, ptx_diagnostics,
        &mut index, &project_path, &include_project, &format, &coverage_file,
        &language, &path_pattern, exclude_tests, limit, quiet, include_excluded,
        files_with_matches, count, max_module_lines, apply, fail_on_empty, &query
    ).await {
        return res;
    }

    // -- Execute semantic query + enrich + output --
    let effective_include_source = source_wanted(include_source, code, is_regex_or_literal);
    let (merge_language, merge_exclude_file, merge_exclude) =
        merge_scope(is_regex_or_literal, &language, &exclude_file, &exclude);

    let mut results = ranked_results(
        &index,
        &query,
        RankedQuery {
            limit,
            exclude_tests,
            definition_type: &definition_type,
            hybrid: is_search_mode_hybrid,
            min_grade,
            max_complexity,
            language,
            path_pattern,
            files,
            include_source: effective_include_source,
            rank_by: &rank_by,
            min_pagerank,
            regex,
            literal,
            case_sensitive,
            ignore_case,
            exclude,
            exclude_file,
        },
    )?;
    profile.phase("query");
    apply_all_enrichments(
        &mut results,
        &project_path,
        quiet,
        churn,
        duplicates,
        entropy,
        faults,
        coverage,
        uncovered_only,
        &coverage_file,
        &coverage_diff,
    )
    .await;
    profile.phase("enrich");
    apply_post_enrichment_sort(&mut results, &rank_by);

    let git_data = fetch_git_data(git_history, &project_path, &query, limit, &index, quiet)?;
    profile.phase("git_history");

    if !is_regex_or_literal {
        backfill_results_source(&mut results, &index);
    }

    let merge_ctx = MergeContext {
        query: &query,
        literal,
        ignore_case,
        language: &merge_language,
        exclude_file: &merge_exclude_file,
        exclude: &merge_exclude,
        project_path: &project_path,
        is_regex_or_literal,
        exclude_tests,
    };
    let raw_results = merge_raw_results(
        is_regex_or_literal,
        quiet,
        &query,
        limit,
        &merge_ctx,
        context_lines,
        after_context,
        before_context,
        &results,
    );

    let mut has_hits = !results.is_empty()
        || !raw_results.is_empty()
        || git_data.as_ref().is_some_and(|(hits, _)| !hits.is_empty());
    emit_query_output(
        &results,
        &raw_results,
        &git_data,
        &query,
        &format,
        effective_include_source,
        coverage,
        files_with_matches,
        count,
        context_lines,
        after_context,
        before_context,
        &merge_ctx,
        &project_path,
        &index,
        max_lines_per_result,
    )?;
    profile.phase("output");

    // -- Append document results (default on for semantic mode) --
    //
    // `--files-with-matches` and `--count` are whole-output contracts, not
    // section styles: `rg -l` prints one path per line and `rg -c` prints
    // `path:n`, and nothing else. The code printer honoured them while the
    // document printer kept dumping numbered markdown snippets after the
    // paths, so `pmat query h --files-with-matches | while read f` fed 1.6KB of
    // prose to a loop expecting filenames. Suppressed here, at the one place
    // the section is emitted, rather than taught to each printer.
    if should_emit_docs_section(docs, is_regex_or_literal, files_with_matches, count) {
        has_hits |= emit_docs_section(&query, limit, &project_path, &format, quiet, &doc_files)? > 0;
        profile.phase("docs");
    }

    profile.emit(quiet);
    fail_on_empty_verdict(fail_on_empty, has_hits, &query)
}

/// `pmat query ""` used to panic; only the modes that list something need no text.
fn check_query_text(query: &str, has_mode: bool) -> anyhow::Result<()> {
    if has_mode || !query.is_empty() {
        return Ok(());
    }
    Err(crate::cli_exit::with_code(
        crate::cli_exit::ExitCode::MisuseError,
        anyhow::anyhow!(
            "no query text. Only --coverage-gaps, --extract-candidates, --suggest-rename, \
             --ptx-flow and --ptx-diagnostics work without one"
        ),
    ))
}

/// Without an index `--literal` and `--regex` scan the files (#2074).
///
/// `--format json` stays on the indexed path so machine callers (e.g. issue-closure-gate)
/// always receive function-level JSON fields (`file_path`, `start_line`, `function_name`).
fn falls_back_to_raw(format: &QueryOutputFormat, project_path: &Path, quiet: bool) -> bool {
    if matches!(format, QueryOutputFormat::Json) || project_has_index(project_path) {
        return false;
    }
    if !quiet {
        eprintln!("No index found; falling back to raw file scan for --literal/--regex");
    }
    true
}

/// #2226: refuse `--files` with a mode it does not apply to. `mode_flag_set` is
/// whether any mode flag the user typed conflicts with it. Checked against the
/// user's own flags and `--search-mode`, before `resolve_search_mode` rewrites
/// `literal` for `lexical`/`hybrid` (which would name `--literal`).
fn check_files_flag(
    files: &[String],
    search_mode: Option<&str>,
    mode_flag_set: bool,
) -> anyhow::Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    if let Some(mode) = search_mode.filter(|m| *m != "semantic") {
        anyhow::bail!(
            "--files is not supported with --search-mode {mode} yet; use --search-mode semantic or drop --files"
        );
    }
    if mode_flag_set {
        anyhow::bail!(
            "--files applies to semantic query results only; drop --files or the mode flag it conflicts with"
        );
    }
    Ok(())
}

/// #2107: reject an unknown `--language` before any mode dispatches (coverage-gaps
/// and extract-candidates never reach the search wiring).
fn validate_language_arg(language: &Option<String>) -> anyhow::Result<()> {
    if let Some(lang) = language {
        crate::services::agent_context::query::raw_search::validate_language_filter(lang)
            .map_err(anyhow::Error::msg)?;
    }
    Ok(())
}

/// GH-2229: `--quiet` (global) and the json format both silence status lines.
fn quiet_output(quiet_flag: bool, format: &QueryOutputFormat) -> bool {
    quiet_flag || matches!(format, QueryOutputFormat::Json)
}

/// Source code is shown when asked for, or always for regex/literal runs.
fn source_wanted(include_source: bool, code: bool, is_regex_or_literal: bool) -> bool {
    include_source || code || is_regex_or_literal
}

/// Merge scope for raw-search results: language and exclude filters apply only
/// to regex/literal runs. Returns `(language, exclude_file, exclude)`.
fn merge_scope(
    is_regex_or_literal: bool,
    language: &Option<String>,
    exclude_file: &[String],
    exclude: &[String],
) -> (Option<String>, Vec<String>, Vec<String>) {
    if is_regex_or_literal {
        (language.clone(), exclude_file.to_vec(), exclude.to_vec())
    } else {
        (None, Vec::new(), Vec::new())
    }
}

/// Exit verdict for `--fail-on-empty` (grep-style): an error, so exit 1, when
/// the query produced no hit in any section, documents included.
pub(super) fn fail_on_empty_verdict(
    fail_on_empty: bool,
    has_hits: bool,
    query: &str,
) -> anyhow::Result<()> {
    if fail_on_empty && !has_hits {
        anyhow::bail!("no matches for: {query}");
    }
    Ok(())
}

/// Everything `handle_query` hands to the ranking step: the CLI limit, the
/// post-ranking filters, and the options that reach the index engine.
pub(super) struct RankedQuery<'a> {
    pub limit: usize,
    pub exclude_tests: bool,
    pub definition_type: &'a Option<String>,
    pub hybrid: bool,
    pub min_grade: Option<String>,
    pub max_complexity: Option<u32>,
    pub language: Option<String>,
    pub path_pattern: Option<String>,
    pub files: Vec<String>,
    pub include_source: bool,
    pub rank_by: &'a Option<String>,
    pub min_pagerank: Option<f32>,
    pub regex: bool,
    pub literal: bool,
    pub case_sensitive: bool,
    pub ignore_case: bool,
    pub exclude: Vec<String>,
    pub exclude_file: Vec<String>,
}

/// Rank, filter and truncate (#2221): `--exclude-tests` reaches the engine, a
/// `--type` filter sees every ranked row, and `limit` truncates last.
pub(super) fn ranked_results(
    index: &crate::services::agent_context::AgentContextIndex,
    query: &str,
    q: RankedQuery<'_>,
) -> anyhow::Result<Vec<crate::services::agent_context::QueryResult>> {
    // #2226: with `--files` the engine must not truncate to `limit` before the
    // file filter runs, so fetch every row and let `limit` truncate last.
    let fetch_limit = if q.files.is_empty() {
        engine_fetch_limit(q.limit, q.definition_type, q.exclude_tests)
    } else {
        usize::MAX
    };
    let options = build_query_options(
        fetch_limit,
        q.min_grade,
        q.max_complexity,
        q.language,
        q.path_pattern,
        q.include_source,
        q.rank_by,
        q.min_pagerank,
        q.regex,
        q.literal,
        q.case_sensitive,
        q.ignore_case,
        q.exclude,
        q.exclude_file,
        q.exclude_tests,
    );
    let mut results = if q.hybrid {
        hybrid_results(index, query, options, fetch_limit)?
    } else {
        index
            .query(query, options)
            .map_err(|e| anyhow::anyhow!("{}", e))?
    };
    apply_result_filters(&mut results, q.exclude_tests, q.definition_type);
    apply_files_filter(&mut results, &q.files);
    results.truncate(effective_limit(q.limit));
    Ok(results)
}

/// Hybrid mode (issue #562): run both lexical and semantic, RRF-fuse the two
/// ranked lists at k=60 (matches `pmat semantic search --search-mode hybrid`).
/// The lexical pass uses `options` as built; the semantic pass uses a clone
/// with the search mode forced to Semantic.
fn hybrid_results(
    index: &crate::services::agent_context::AgentContextIndex,
    query: &str,
    options: crate::services::agent_context::QueryOptions,
    fetch_limit: usize,
) -> anyhow::Result<Vec<crate::services::agent_context::QueryResult>> {
    let lexical_options = options.clone();
    let mut semantic_options = options;
    semantic_options.search_mode = crate::services::agent_context::SearchMode::Semantic;
    let lexical_results = index
        .query(query, lexical_options)
        .map_err(|e| anyhow::anyhow!("{}", e))?;
    let semantic_results = index
        .query(query, semantic_options)
        .map_err(|e| anyhow::anyhow!("{}", e))?;
    if rag_fusion::use_aprender_rag_rrf() {
        Ok(rag_fusion::fuse_aprender_rag_rrf(
            lexical_results,
            semantic_results,
            fetch_limit,
        ))
    } else {
        Ok(rrf_fuse(lexical_results, semantic_results, fetch_limit))
    }
}

/// RRF (Reciprocal Rank Fusion) of two ranked QueryResult lists at k=60.
///
/// Issue #562: implements `--search-mode hybrid`. Each result is identified
/// by `(file_path, function_name)`; ranks are 1-indexed; the fused score is
/// the sum of `1 / (k + rank)` across the two lists. Returns the top `limit`
/// fused results, with `relevance_score` overwritten to the fused score so
/// downstream sorts surface the merged ranking. The original
/// `QueryResult` payloads (source, signature, quality annotations, etc.)
/// are preserved from whichever list saw the function first — typically the
/// lexical pass since both lists hit the same index.
fn rrf_fuse(
    lexical: Vec<crate::services::agent_context::QueryResult>,
    semantic: Vec<crate::services::agent_context::QueryResult>,
    limit: usize,
) -> Vec<crate::services::agent_context::QueryResult> {
    use std::collections::HashMap;
    const K: f32 = 60.0;

    // Key on (file_path, function_name) — same pair the rest of the
    // pipeline uses to dedupe.
    let mut fused: HashMap<(String, String), (f32, crate::services::agent_context::QueryResult)> =
        HashMap::new();

    for (rank, result) in lexical.into_iter().enumerate() {
        let key = (result.file_path.clone(), result.function_name.clone());
        let rrf = 1.0_f32 / (K + (rank as f32 + 1.0));
        fused
            .entry(key)
            .and_modify(|(score, _)| *score += rrf)
            .or_insert((rrf, result));
    }
    for (rank, result) in semantic.into_iter().enumerate() {
        let key = (result.file_path.clone(), result.function_name.clone());
        let rrf = 1.0_f32 / (K + (rank as f32 + 1.0));
        fused
            .entry(key)
            .and_modify(|(score, _)| *score += rrf)
            .or_insert((rrf, result));
    }

    let mut merged: Vec<(f32, crate::services::agent_context::QueryResult)> =
        fused.into_values().collect();
    merged.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    merged
        .into_iter()
        .take(limit)
        .map(|(score, mut r)| {
            r.relevance_score = score;
            r
        })
        .collect()
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
fn resolve_search_mode(
    search_mode: Option<&str>,
    regex: bool,
    literal: bool,
) -> (bool, bool, bool, bool) {
    let search_mode_normalized = search_mode.map(|s| s.to_lowercase());
    let is_search_mode_hybrid = matches!(search_mode_normalized.as_deref(), Some("hybrid"));
    let is_search_mode_lexical = matches!(search_mode_normalized.as_deref(), Some("lexical"));
    let (regex, literal) = if is_search_mode_lexical || is_search_mode_hybrid {
        (false, true)
    } else {
        (regex, literal)
    };
    (regex, literal, is_search_mode_hybrid, is_search_mode_lexical)
}

#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
async fn dispatch_special_modes(
    coverage_gaps: bool,
    extract_candidates: bool,
    suggest_rename: bool,
    ptx_flow: bool,
    ptx_diagnostics: bool,
    index: &mut crate::services::agent_context::AgentContextIndex,
    project_path: &PathBuf,
    include_project: &[PathBuf],
    format: &QueryOutputFormat,
    coverage_file: &Option<PathBuf>,
    language: &Option<String>,
    path_pattern: &Option<String>,
    exclude_tests: bool,
    limit: usize,
    quiet: bool,
    include_excluded: bool,
    files_with_matches: bool,
    count: bool,
    max_module_lines: usize,
    apply: bool,
    fail_on_empty: bool,
    query: &str,
) -> Option<anyhow::Result<()>> {
    if coverage_gaps {
        let siblings = collect_siblings(project_path, include_project);
        return Some(
            handle_coverage_gaps_mode(
                index, project_path, format, coverage_file, language, path_pattern, exclude_tests,
                limit, quiet, include_excluded, files_with_matches, count, &siblings,
                fail_on_empty, query,
            )
            .await,
        );
    }
    if extract_candidates {
        return Some(
            handle_extract_candidates_mode(
                index, project_path, format, language, path_pattern, exclude_tests, limit, quiet,
                max_module_lines, fail_on_empty, query,
            )
            .await,
        );
    }
    if suggest_rename {
        return Some(handle_suggest_rename_mode(
            index, project_path, format, path_pattern, limit, quiet, apply, fail_on_empty, query,
        ));
    }
    if let Some(output) = handle_ptx_modes(ptx_flow, ptx_diagnostics, index, format) {
        print!("{output}");
        return Some(Ok(()));
    }
    None
}

/// May the supplementary `-- Document Results --` section be printed?
///
/// `--files-with-matches` and `--count` are contracts over the WHOLE of
/// stdout, matching `rg -l` / `rg -c`: one path per line, or one `path:count`
/// per line, and nothing else. The code printer honoured them while this
/// section printed unconditionally, so `pmat query h --files-with-matches`
/// emitted two paths followed by 1.6KB of numbered markdown snippets. THE one
/// place that decision is made — a new supplementary section consults this
/// rather than re-deriving it.
fn project_has_index(project_path: &std::path::Path) -> bool {
    let pmat_dir = project_path.join(".pmat");
    pmat_dir.join("context.db").is_file() || pmat_dir.join("context.idx").exists()
}

fn should_emit_docs_section(
    docs: bool,
    is_regex_or_literal: bool,
    files_with_matches: bool,
    count: bool,
) -> bool {
    docs && !is_regex_or_literal && !files_with_matches && !count
}

#[cfg(test)]
mod fail_on_empty_special_mode_tests {
    use super::*;

    /// Runs the real `handle_query` entry point with one special mode on.
    fn run(
        project: &std::path::Path,
        coverage_gaps: bool,
        extract_candidates: bool,
        fail_on_empty: bool,
        coverage_file: Option<PathBuf>,
    ) -> anyhow::Result<()> {
        run_with(project, coverage_gaps, extract_candidates, false, fail_on_empty, coverage_file)
    }

    fn run_with(
        project: &std::path::Path,
        coverage_gaps: bool,
        extract_candidates: bool,
        suggest_rename: bool,
        fail_on_empty: bool,
        coverage_file: Option<PathBuf>,
    ) -> anyhow::Result<()> {
        let query = "";
        tokio::runtime::Runtime::new()
            .expect("a tokio runtime for the test")
            .block_on(handle_query(
                query.to_string(),     // query
                50,                    // limit
                None,                  // min_grade
                None,                  // max_complexity
                None,                  // language
                None,                  // path_pattern
                Vec::new(),            // files
                project.to_path_buf(), // project_path
                QueryOutputFormat::Text,
                false,         // include_source
                true,          // rebuild_index
                false,         // exclude_tests
                None,          // rank_by
                None,          // min_pagerank
                Vec::new(),    // include_project
                false,         // churn
                false,         // duplicates
                false,         // entropy
                false,         // faults
                false,         // coverage
                false,         // uncovered_only
                None,          // coverage_diff
                coverage_file, // coverage_file
                coverage_gaps,
                false,        // include_excluded
                None,         // definition_type
                false,        // code
                false,        // git_history
                false,        // regex
                false,        // literal
                None,         // search_mode
                false,        // raw
                false,        // case_sensitive
                false,        // ignore_case
                Vec::new(),   // exclude
                Vec::new(),   // exclude_file
                false,        // files_with_matches
                false,        // count
                fail_on_empty,
                None,  // after_context
                None,  // before_context
                None,  // context_lines
                false, // ptx_flow
                false, // ptx_diagnostics
                suggest_rename,
                false, // apply
                false, // docs
                false, // docs_only
                extract_candidates,
                100, // max_module_lines
                0,   // max_files
                crate::services::agent_context::DEFAULT_MAX_LINES_PER_RESULT, // max_lines_per_result
                false, // quiet_flag
            ))
    }

    fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("a temp dir for the test");
        for (rel, body) in files {
            let path = dir.path().join(rel);
            std::fs::create_dir_all(path.parent().expect("a parent dir")).expect("create dir");
            std::fs::write(&path, body).expect("write fixture file");
        }
        dir
    }

    const NO_FUNCTIONS: &[(&str, &str)] = &[("src/lib.rs", "// nothing to find here\n")];

    const PARSERS: &str = "pub fn parse_header(s: &str) -> usize { s.len() }\n\
        pub fn parse_body(s: &str) -> usize { s.len() + 1 }\n\
        pub fn parse_footer(s: &str) -> usize { s.len() + 2 }\n\
        pub fn parse_trailer(s: &str) -> usize { s.len() + 3 }\n";

    /// `pmat query` and `pmat query --suggest-rename` without a text panicked.
    #[test]
    fn a_query_without_a_text_or_a_mode_is_refused() {
        let dir = project(NO_FUNCTIONS);
        let refused = run(dir.path(), false, false, false, None).expect_err("no query text");
        assert_eq!(
            crate::cli_exit::code_for(&refused),
            crate::cli_exit::ExitCode::MisuseError
        );
        run_with(dir.path(), false, false, true, false, None).expect("a mode needs no text");
    }

    /// #2225: `--coverage-gaps --fail-on-empty` exits 1 when nothing has a gap.
    #[test]
    fn coverage_gaps_with_no_results_fails_under_fail_on_empty() {
        let dir = project(NO_FUNCTIONS);
        let err = run(dir.path(), true, false, true, None)
            .expect_err("zero coverage gaps with --fail-on-empty must be an error");
        assert!(err.to_string().contains("no matches for"), "got {err}");
        run(dir.path(), true, false, false, None).expect("without the flag, zero gaps exit 0");
    }

    /// #2225: `--coverage-gaps --fail-on-empty` exits 0 when a gap is listed.
    #[test]
    fn coverage_gaps_with_results_passes_under_fail_on_empty() {
        let dir = project(&[
            ("src/lib.rs", "pub fn gap_fn() -> u32 { 1 }\n"),
            ("lcov.info", "SF:src/lib.rs\nDA:1,0\nLF:1\nLH:0\nend_of_record\n"),
        ]);
        run(dir.path(), true, false, true, Some(dir.path().join("lcov.info")))
            .expect("a function with an uncovered line must pass --fail-on-empty");
    }

    /// #2225: `--suggest-rename --fail-on-empty` exits 1 when no suggestion exists.
    #[test]
    fn suggest_rename_with_no_results_fails_under_fail_on_empty() {
        let dir = project(NO_FUNCTIONS);
        let err = run_with(dir.path(), false, false, true, true, None)
            .expect_err("zero rename suggestions with --fail-on-empty must be an error");
        assert!(err.to_string().contains("no matches for"), "got {err}");
        run_with(dir.path(), false, false, true, false, None)
            .expect("without the flag, zero suggestions exit 0");
    }

    /// #2225: `--extract-candidates --fail-on-empty` exits 1 when no group exists.
    #[test]
    fn extract_candidates_with_no_results_fails_under_fail_on_empty() {
        let dir = project(NO_FUNCTIONS);
        let err = run(dir.path(), false, true, true, None)
            .expect_err("zero extraction groups with --fail-on-empty must be an error");
        assert!(err.to_string().contains("no matches for"), "got {err}");
        run(dir.path(), false, true, false, None).expect("without the flag, zero groups exit 0");
    }

    /// #2225: `--extract-candidates --fail-on-empty` exits 0 when a group exists.
    #[test]
    fn extract_candidates_with_results_passes_under_fail_on_empty() {
        let dir = project(&[("src/lib.rs", PARSERS)]);
        run(dir.path(), false, true, true, None)
            .expect("a prefix group of four functions must pass --fail-on-empty");
    }
}

#[cfg(test)]
mod ranked_query_tests {
    use crate::cli::handlers::query_handler::indexing::load_query_index;
    use super::{ranked_results, RankedQuery};
    use crate::services::agent_context::{AgentContextIndex, QueryResult};
    use std::process::Command;

    /// A repository with 12 `#[test]` functions that outrank one plain function and
    /// one struct for the query `frobnicate`. The names carry no `test_` prefix, so
    /// only the engine's attribute check can drop them.
    fn fixture() -> (tempfile::TempDir, AgentContextIndex) {
        let dir = tempfile::tempdir().expect("a temp dir for the test");
        let mut src = String::new();
        for n in 0..12 {
            src.push_str(&format!(
                "/// frobnicate frobnicate frobnicate {n}\n#[test]\npub fn frobnicate_case_{n}() -> u32 {{ {n} }}\n"
            ));
        }
        src.push_str("/// frobnicate once\npub fn frobnicate_widget() -> u32 { 99 }\n");
        src.push_str("/// frobnicate once\npub fn frobnicate_gadget() -> u32 { 98 }\n");
        src.push_str("/// frobnicate once\npub fn frobnicate_sprocket() -> u32 { 97 }\n");
        src.push_str("/// frobnicate once\npub struct Widgetry {\n    pub size: u32,\n}\n");
        std::fs::create_dir_all(dir.path().join("src")).expect("create src");
        std::fs::create_dir_all(dir.path().join("examples")).expect("create examples");
        std::fs::write(
            dir.path().join("examples/demo.rs"),
            "/// frobnicate frobnicate frobnicate frobnicate\npub fn frobnicate_demo_a() -> u32 { 1 }\n/// frobnicate frobnicate frobnicate frobnicate\npub fn frobnicate_demo_b() -> u32 { 2 }\n",
        )
        .expect("write the examples fixture");
        std::fs::write(dir.path().join("src/lib.rs"), src).expect("write the fixture");
        for args in [
            vec!["init", "-q"],
            vec!["add", "-A"],
            vec![
                "-c",
                "user.name=pmat-test",
                "-c",
                "user.email=pmat-test@example.invalid",
                "commit",
                "-q",
                "-m",
                "root",
            ],
        ] {
            let status = Command::new("git")
                .args(&args)
                .current_dir(dir.path())
                .status()
                .expect("git must be installed to run this test");
            assert!(status.success(), "git {args:?} failed");
        }
        let index = load_query_index(&dir.path().to_path_buf(), true, &[], true, 0)
            .expect("build the fixture index");
        (dir, index)
    }

    fn run(
        index: &AgentContextIndex,
        limit: usize,
        exclude_tests: bool,
        definition_type: &Option<String>,
        hybrid: bool,
    ) -> Vec<QueryResult> {
        ranked_results(
            index,
            "frobnicate",
            RankedQuery {
                limit,
                exclude_tests,
                definition_type,
                hybrid,
                min_grade: None,
                max_complexity: None,
                language: None,
                path_pattern: None,
                files: Vec::new(),
                include_source: false,
                rank_by: &None,
                min_pagerank: None,
                regex: false,
                literal: false,
                case_sensitive: false,
                ignore_case: false,
                exclude: Vec::new(),
                exclude_file: Vec::new(),
            },
        )
        .expect("the ranked query must succeed")
    }

    fn names(results: &[QueryResult]) -> Vec<&str> {
        results.iter().map(|r| r.function_name.as_str()).collect()
    }

    /// #2221: `--exclude-tests --limit 3` over 12 outranking test functions
    /// still returns the non-test match.
    #[test]
    fn exclude_tests_is_applied_before_the_limit_cuts() {
        let (_dir, index) = fixture();
        let results = run(&index, 3, true, &None, false);
        let found = names(&results);
        assert!(found.contains(&"frobnicate_widget"), "got {found:?}");
        assert!(found.iter().all(|n| !n.starts_with("frobnicate_case_")), "got {found:?}");
    }

    /// #2221: the engine keeps examples/ rows that the post-filter drops, so
    /// `--exclude-tests --limit 3` must still return 3 rows (plain and hybrid).
    #[test]
    fn exclude_tests_returns_a_full_page_past_dropped_examples() {
        let (_dir, index) = fixture();
        for hybrid in [false, true] {
            let results = run(&index, 3, true, &None, hybrid);
            assert_eq!(results.len(), 3, "hybrid={hybrid} got {:?}", names(&results));
            assert!(
                results.iter().all(|r| !r.file_path.starts_with("examples/")),
                "hybrid={hybrid} got {:?}",
                names(&results)
            );
        }
    }

    /// #2221: `--type struct --limit 1` sees every ranked row, not the top one.
    #[test]
    fn type_filter_is_applied_before_the_limit_cuts() {
        let (_dir, index) = fixture();
        let results = run(&index, 1, false, &Some("struct".to_string()), false);
        assert_eq!(names(&results), vec!["Widgetry"]);
    }

    /// #2221: a type filter fetches every row, so the CLI limit must truncate.
    #[test]
    fn the_limit_truncates_after_a_type_filter() {
        let (_dir, index) = fixture();
        let results = run(&index, 3, false, &Some("fn".to_string()), false);
        assert_eq!(results.len(), 3, "got {:?}", names(&results));
    }

    #[test]
    fn gitignore_is_honoured_outside_git_checkout() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("src")).expect("mkdir src");
        std::fs::write(dir.path().join(".gitignore"), "src/ignored.rs\n").expect("write gitignore");
        std::fs::write(dir.path().join("src/kept.rs"), "pub fn kept_fn() {}\n").expect("write kept");
        std::fs::write(dir.path().join("src/ignored.rs"), "pub fn ignored_fn() {}\n")
            .expect("write ignored");

        let index =
            crate::services::agent_context::AgentContextIndex::build(dir.path()).expect("build");
        let names: Vec<&str> = index
            .all_functions()
            .iter()
            .map(|f| f.function_name.as_str())
            .collect();
        assert!(names.contains(&"kept_fn"), "got {names:?}");
        assert!(!names.contains(&"ignored_fn"), "ignored file leaked: {names:?}");
    }

    #[test]
    fn project_has_index_detects_absence_and_presence() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        assert!(!super::project_has_index(dir.path()));
        std::fs::create_dir_all(dir.path().join(".pmat")).expect("mkdir .pmat");
        std::fs::write(dir.path().join(".pmat/context.db"), b"stub").expect("write db");
        assert!(super::project_has_index(dir.path()));
    }
}
