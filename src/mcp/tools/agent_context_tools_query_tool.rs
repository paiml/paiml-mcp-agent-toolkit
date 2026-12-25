// QueryCodeTool implementation
// Split from agent_context_tools.rs for maintainability

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QueryOutputFormat {
    Detailed,
    Compact,
    FilesOnly,
}

fn parse_output_format(params: &Value) -> Result<QueryOutputFormat, ToolError> {
    match string(params, "format")? {
        None | Some("detailed") => Ok(QueryOutputFormat::Detailed),
        Some("compact") => Ok(QueryOutputFormat::Compact),
        Some("files_only") => Ok(QueryOutputFormat::FilesOnly),
        Some(other) => Err(ToolError::invalid(format!(
            "Invalid format: {other:?}. Expected one of: compact, detailed, files_only"
        ))),
    }
}

fn format_detailed_result(r: &crate::services::agent_context::QueryResult, max_lines: usize) -> Value {
    let mut result = json!({
        "id": format!("{}::{}", r.file_path, r.function_name),
        "name": r.function_name,
        "file_path": r.file_path,
        "start_line": r.start_line,
        "end_line": r.end_line,
        "language": r.language,
        "relevance_score": r.relevance_score,
        "quality": {
            "grade": r.tdg_grade,
            "complexity": r.complexity,
            "tdg_score": r.tdg_score,
            "big_o": r.big_o,
            "satd_count": r.satd_count,
            "loc": r.loc
        },
        "signature": r.signature
    });

    if let Some(doc) = &r.doc_comment {
        result["doc_comment"] = json!(doc);
    }
    if let Some(source) = &r.source {
        crate::services::agent_context::insert_capped_source(&mut result, source, max_lines);
    }
    if !r.calls.is_empty() {
        result["calls"] = json!(r.calls);
    }
    if !r.called_by.is_empty() {
        result["called_by"] = json!(r.called_by);
    }
    result
}

fn format_compact_result(r: &crate::services::agent_context::QueryResult, max_lines: usize) -> Value {
    let mut result = json!({
        "id": format!("{}::{}", r.file_path, r.function_name),
        "file_path": r.file_path,
        "lines": [r.start_line, r.end_line],
        "signature": r.signature,
        "grade": r.tdg_grade,
        "complexity": r.complexity
    });
    if let Some(source) = &r.source {
        crate::services::agent_context::insert_capped_source(&mut result, source, max_lines);
    }
    result
}

fn deduplicated_files(results: &[crate::services::agent_context::QueryResult]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut files = Vec::new();
    for r in results {
        if seen.insert(r.file_path.as_str()) {
            files.push(r.file_path.clone());
        }
    }
    files
}

fn build_query_response(
    results: &[crate::services::agent_context::QueryResult],
    matched: usize,
    format: QueryOutputFormat,
    query_time_ms: u64,
    manifest: &crate::services::agent_context::IndexManifest,
    max_lines: usize,
) -> Value {
    let stats = json!({
        "function_count": manifest.function_count,
        "file_count": manifest.file_count,
        "avg_tdg_score": manifest.avg_tdg_score
    });
    let mut response = match format {
        QueryOutputFormat::FilesOnly => {
            let files = deduplicated_files(results);
            let total = files.len();
            json!({
                "files": files,
                "total": total,
                "query_time_ms": query_time_ms,
                "index_stats": stats
            })
        }
        QueryOutputFormat::Compact => {
            let results_json: Vec<Value> =
                results.iter().map(|r| format_compact_result(r, max_lines)).collect();
            json!({
                "results": results_json,
                "total": results.len(),
                "query_time_ms": query_time_ms,
                "index_stats": stats
            })
        }
        QueryOutputFormat::Detailed => {
            let results_json: Vec<Value> =
                results.iter().map(|r| format_detailed_result(r, max_lines)).collect();
            json!({
                "results": results_json,
                "total": results.len(),
                "query_time_ms": query_time_ms,
                "index_stats": stats
            })
        }
    };
    // `matched` counts rows before `limit`; `returned` counts the function rows
    // this response carries. `total` stays an alias of `returned` (FilesOnly: the
    // distinct file count) for one release.
    let returned = results.len();
    response["matched"] = json!(matched);
    response["returned"] = json!(returned);
    response["truncated"] = json!(matched > returned);
    response["index"] = format_index_freshness_json(manifest);
    response
}

fn format_index_freshness_json(manifest: &crate::services::agent_context::IndexManifest) -> Value {
    let freshness = manifest.freshness();
    let stale_json = match freshness.status {
        crate::services::agent_context::FreshnessStatus::Fresh => json!(false),
        crate::services::agent_context::FreshnessStatus::Stale => json!(true),
        crate::services::agent_context::FreshnessStatus::CouldNotDetermine => {
            json!("could_not_determine")
        }
    };
    json!({
        "built_at": freshness.built_at,
        "workspace_root": manifest.project_root,
        "head_sha": freshness.head_sha,
        "current_head": freshness.current_head,
        "stale": stale_json,
        "freshness_status": freshness.status.as_str(),
    })
}

impl QueryCodeTool {
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Create a new instance.
    pub fn new(manager: Arc<IndexManager>) -> Self {
        Self { manager }
    }

    /// Schema.
    pub fn schema() -> Value {
        json!({
            "name": "pmat_query_code",
            "description": "USE THIS FIRST for code search before grep/rg/find. Semantic BM25 + AST + TDG quality-annotated search across functions, call graphs, and docs. Response counts: 'matched' is the number of matches before 'limit' is applied, 'returned' is the number of function results in this response, 'truncated' is true when matched > returned. 'total' is an alias of 'returned' kept for one release; with format 'files_only' 'total' is the distinct file count.",
            "parameters": {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Natural language search query (e.g., 'error handling', 'parse JSON', 'validate user input')"
                    },
                    "limit": {
                        "type": "integer",
                        "description": "Maximum number of results (default: 10, max: 100)",
                        "minimum": 1,
                        "maximum": 100,
                        "default": 10
                    },
                    // The enum used to list five letters while the filter
                    // underneath accepted all eleven grades case-insensitively,
                    // so `A-` and `a` worked but were undocumented, and `Z`
                    // was neither documented nor rejected — it just returned
                    // `total: 0`. Schema and validator now name the same set.
                    "min_grade": {
                        "type": "string",
                        "enum": min_grade_enum(),
                        "description": "Minimum TDG grade filter (A+ is best). Case-insensitive."
                    },
                    "max_complexity": {
                        "type": "integer",
                        "description": "Maximum cyclomatic complexity filter",
                        "minimum": 1,
                        "maximum": 100
                    },
                    "language": {
                        "type": "string",
                        "enum": ["rust", "typescript", "python", "go", "c", "cpp", "lean", "rattle", "antt"],
                        "description": "Filter by programming language"
                    },
                    "path_pattern": {
                        "type": "string",
                        "description": "File path pattern filter (e.g., 'src/handlers', 'tests/')"
                    },
                    "paths": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Exact repo-relative file paths to restrict results to (applied before limit)."
                    },
                    "project_path": {
                        "type": "string",
                        "description": "Workspace root directory to query (default: the server's configured root). Must be an existing directory inside the configured workspace root; paths outside it are rejected unless the server was started with PMAT_ALLOWED_WORKSPACES listing that root (platform path-list)."
                    },
                    "format": {
                        "type": "string",
                        "enum": ["compact", "detailed", "files_only"],
                        "default": "detailed",
                        "description": "Format of the output: 'detailed' (default, full metadata), 'compact' (fewer fields per result: id, file_path, lines, signature, grade, complexity; source only with include_source, capped by max_lines_per_result), or 'files_only' (deduplicated matching file paths)."
                    },
                    "exclude_tests": {
                        "type": "boolean",
                        "default": false,
                        "description": "Exclude test files and test functions (tests/, *_tests.rs, *_test.rs, tests.rs, *.test.ts, *.spec.ts, *.test.js, *.spec.js, test_*, and functions marked #[test], #[tokio::test], #[rstest] or #[cfg(test)], and functions inside an inline #[cfg(test)] mod). Default false: tests stay searchable."
                    },
                    "include_source": {
                        "type": "boolean",
                        "description": "Include full source code in results (default: false)",
                        "default": false
                    },
                    "rebuild_index": {
                        "type": "boolean",
                        "description": "Force rebuild the index before querying (default: false)",
                        "default": false
                    },
                    "max_lines_per_result": {
                        "type": "integer",
                        "description": "Maximum source lines returned per result (default: 60; 0 = no cap). A longer body returns its first N lines with source_truncated true and source_total_lines set.",
                        "minimum": 0,
                        "default": 60
                    }
                },
                "required": ["query"]
            }
        })
    }

    async fn resolve_index(
        &self,
        project_path: Option<&std::path::Path>,
        rebuild_index: bool,
    ) -> Result<Arc<AgentContextIndex>, ToolError> {
        let idx = match (project_path, rebuild_index) {
            (Some(path), true) => self.manager.rebuild_index_for(path).await?,
            (Some(path), false) => self.manager.get_index_for(path).await?,
            (None, true) => self.manager.rebuild_index().await?,
            (None, false) => self.manager.get_index().await?,
        };
        if let Some(path) = project_path {
            idx.manifest()
                .verify_workspace_root(path)
                .map_err(ToolError::Internal)?;
        }
        Ok(idx)
    }
}

fn parse_paths(params: &Value) -> Result<Vec<String>, ToolError> {
    let Some(val) = params.get("paths") else {
        return Ok(Vec::new());
    };
    if val.is_null() {
        return Ok(Vec::new());
    }
    let arr = val
        .as_array()
        .ok_or_else(|| ToolError::invalid("Parameter 'paths' must be an array of strings"))?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let s = item
            .as_str()
            .ok_or_else(|| ToolError::invalid("Every entry in 'paths' must be a string"))?;
        out.push(s.trim_start_matches("./").to_string());
    }
    Ok(out)
}

fn execute_with_paths(
    index: &AgentContextIndex,
    query: &str,
    mut options: QueryOptions,
    paths: &[String],
) -> Result<(Vec<crate::services::agent_context::QueryResult>, usize), ToolError> {
    let final_limit = options.limit;
    if !paths.is_empty() {
        options.limit = usize::MAX;
    }
    let (mut results, mut matched) = index.query_counted(query, options)?;
    if !paths.is_empty() {
        results.retain(|r| {
            let norm = r.file_path.trim_start_matches("./");
            paths.iter().any(|p| p == norm)
        });
        matched = results.len();
        results.truncate(final_limit);
    }
    Ok((results, matched))
}

#[async_trait]
impl McpTool for QueryCodeTool {
    fn name(&self) -> &str {
        "pmat_query_code"
    }

    fn schema(&self) -> Value {
        Self::schema()
    }

    async fn execute(&self, params: Value) -> Result<Value, ToolError> {
        let start = Instant::now();

        let query = params["query"]
            .as_str()
            .ok_or_else(|| ToolError::invalid("Missing required parameter: query"))?;
        if query.trim().is_empty() {
            return Err(ToolError::invalid("Query cannot be empty"));
        }

        let limit = bounded_integer(&params, "limit", 1, 100)?.unwrap_or(10) as usize;
        let min_grade = string(&params, "min_grade")?
            .map(validate_min_grade)
            .transpose()?;
        let max_complexity = bounded_integer(&params, "max_complexity", 1, 100)?.map(|n| n as u32);
        let language = string(&params, "language")?.map(std::string::ToString::to_string);
        if let Some(lang) = &language {
            crate::services::agent_context::query::raw_search::validate_language_filter(lang)
                .map_err(ToolError::invalid)?;
        }
        let path_pattern = string(&params, "path_pattern")?.map(std::string::ToString::to_string);
        let paths = parse_paths(&params)?;
        let project_path = parse_project_path(&params, self.manager.project_root())?;
        let format = parse_output_format(&params)?;
        let exclude_tests = boolean(&params, "exclude_tests")?.unwrap_or(false);
        let include_source = boolean(&params, "include_source")?.unwrap_or(false);
        let rebuild_index = boolean(&params, "rebuild_index")?.unwrap_or(false);
        let max_lines = bounded_integer(&params, "max_lines_per_result", 0, 100_000)?
            .map_or(crate::services::agent_context::DEFAULT_MAX_LINES_PER_RESULT, |n| n as usize);

        let index = self
            .resolve_index(project_path.as_deref(), rebuild_index)
            .await?;

        let options = QueryOptions {
            limit,
            min_grade,
            max_complexity,
            max_loc: None,
            language,
            path_pattern,
            include_source,
            exclude_tests,
            rank_by: Default::default(),
            min_pagerank: None,
            ..Default::default()
        };

        let (results, matched) = execute_with_paths(&index, query, options, &paths)?;

        let query_time_ms = start.elapsed().as_millis() as u64;
        let max_output_bytes = params
            .get("max_output_bytes")
            .and_then(Value::as_u64)
            .map(|n| n as usize);
        let response = build_query_response(
            &results,
            matched,
            format,
            query_time_ms,
            index.manifest(),
            max_lines,
        );
        Ok(crate::utils::output_budget::apply_mcp_output_budget(
            response,
            max_output_bytes,
        ))
    }
}

#[cfg(test)]
mod response_count_tests {
    use super::*;

    fn manifest() -> crate::services::agent_context::IndexManifest {
        crate::services::agent_context::IndexManifest {
            version: "test".to_string(),
            built_at: "2025-01-01T00:00:00Z".to_string(),
            project_root: "/test".to_string(),
            function_count: 0,
            file_count: 0,
            languages: Vec::new(),
            avg_tdg_score: 0.0,
            tdg_scale: crate::services::agent_context::TDG_SCALE.to_string(),
            file_checksums: std::collections::HashMap::new(),
            last_incremental_changes: 0,
            run_counter: 0,
            built_at_commit: None,
        }
    }

    #[test]
    fn response_reports_matched_returned_and_truncated() {
        let m = manifest();
        let cut = build_query_response(&[], 30, QueryOutputFormat::Compact, 0, &m, 60);
        assert_eq!(cut["matched"], 30);
        assert_eq!(cut["returned"], 0);
        assert_eq!(cut["truncated"], true);
        assert_eq!(cut["total"], 0);
        let whole = build_query_response(&[], 0, QueryOutputFormat::Detailed, 0, &m, 60);
        assert_eq!(whole["truncated"], false);
    }
}
