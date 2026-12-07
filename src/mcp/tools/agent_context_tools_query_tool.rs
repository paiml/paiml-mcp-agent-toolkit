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

fn parse_project_path(params: &Value) -> Result<Option<PathBuf>, ToolError> {
    let Some(raw) = string(params, "project_path")? else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ToolError::invalid("project_path cannot be empty"));
    }
    let path = PathBuf::from(trimmed);
    if !path.is_dir() {
        return Err(ToolError::invalid(format!(
            "Invalid project_path: {trimmed:?} is not an existing directory"
        )));
    }
    Ok(Some(path))
}

fn is_test_path(path: &str) -> bool {
    let normalized = path.replace('\\', "/");
    if normalized.starts_with("tests/") || normalized.contains("/tests/") {
        return true;
    }
    let file_name = normalized.rsplit('/').next().unwrap_or(&normalized);
    file_name.starts_with("test_")
        || file_name.ends_with("_tests.rs")
        || file_name.ends_with("_test.rs")
        || file_name.ends_with("_test.go")
        || file_name.ends_with("_test.py")
        || file_name.ends_with(".test.ts")
        || file_name.ends_with(".spec.ts")
        || file_name.ends_with(".test.js")
}

fn is_test_result(r: &crate::services::agent_context::QueryResult) -> bool {
    if is_test_path(&r.file_path) || r.function_name.starts_with("test_") {
        return true;
    }
    r.source
        .as_deref()
        .is_some_and(|src| src.contains("#[test]") || src.contains("#[cfg(test)]"))
}

fn format_detailed_result(r: &crate::services::agent_context::QueryResult) -> Value {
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
        result["source"] = json!(source);
    }
    if !r.calls.is_empty() {
        result["calls"] = json!(r.calls);
    }
    if !r.called_by.is_empty() {
        result["called_by"] = json!(r.called_by);
    }
    result
}

fn format_compact_result(r: &crate::services::agent_context::QueryResult) -> Value {
    let mut result = json!({
        "id": format!("{}::{}", r.file_path, r.function_name),
        "file_path": r.file_path,
        "lines": [r.start_line, r.end_line],
        "signature": r.signature,
        "grade": r.tdg_grade,
        "complexity": r.complexity
    });
    if let Some(source) = &r.source {
        result["source"] = json!(source);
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
    format: QueryOutputFormat,
    query_time_ms: u64,
    manifest: &crate::services::agent_context::IndexManifest,
) -> Value {
    let stats = json!({
        "function_count": manifest.function_count,
        "file_count": manifest.file_count,
        "avg_tdg_score": manifest.avg_tdg_score
    });
    match format {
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
            let results_json: Vec<Value> = results.iter().map(format_compact_result).collect();
            json!({
                "results": results_json,
                "total": results.len(),
                "query_time_ms": query_time_ms,
                "index_stats": stats
            })
        }
        QueryOutputFormat::Detailed => {
            let results_json: Vec<Value> = results.iter().map(format_detailed_result).collect();
            json!({
                "results": results_json,
                "total": results.len(),
                "query_time_ms": query_time_ms,
                "index_stats": stats
            })
        }
    }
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
            "description": "USE THIS FIRST for code search before grep/rg/find. Semantic BM25 + AST + TDG quality-annotated search across functions, call graphs, and docs.",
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
                        "enum": ["rust", "typescript", "python", "go", "c", "cpp"],
                        "description": "Filter by programming language"
                    },
                    "path_pattern": {
                        "type": "string",
                        "description": "File path pattern filter (e.g., 'src/handlers', 'tests/')"
                    },
                    "project_path": {
                        "type": "string",
                        "description": "Optional workspace root directory to query instead of the server's working directory."
                    },
                    "format": {
                        "type": "string",
                        "enum": ["compact", "detailed", "files_only"],
                        "default": "detailed",
                        "description": "Output format: 'detailed' (full metadata), 'compact' (token-budgeted summary), or 'files_only' (deduplicated matching file paths)."
                    },
                    "exclude_tests": {
                        "type": "boolean",
                        "default": false,
                        "description": "Exclude test files and test functions (tests/, *_tests.rs, *_test.rs, test_*)."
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
        match (project_path, rebuild_index) {
            (Some(path), true) => Ok(self.manager.rebuild_index_for(path).await?),
            (Some(path), false) => Ok(self.manager.get_index_for(path).await?),
            (None, true) => Ok(self.manager.rebuild_index().await?),
            (None, false) => Ok(self.manager.get_index().await?),
        }
    }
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
        let project_path = parse_project_path(&params)?;
        let format = parse_output_format(&params)?;
        let exclude_tests = boolean(&params, "exclude_tests")?.unwrap_or(false);
        let include_source = boolean(&params, "include_source")?.unwrap_or(false);
        let rebuild_index = boolean(&params, "rebuild_index")?.unwrap_or(false);

        let index = self
            .resolve_index(project_path.as_deref(), rebuild_index)
            .await?;

        let fetch_limit = if exclude_tests {
            (limit.saturating_mul(3)).min(100)
        } else {
            limit
        };
        let options = QueryOptions {
            limit: fetch_limit,
            min_grade,
            max_complexity,
            max_loc: None,
            language,
            path_pattern,
            include_source,
            rank_by: Default::default(),
            min_pagerank: None,
            ..Default::default()
        };

        let mut results = index.query(query, options)?;
        if exclude_tests {
            results.retain(|r| !is_test_result(r));
            results.truncate(limit);
        }

        let query_time_ms = start.elapsed().as_millis() as u64;
        Ok(build_query_response(
            &results,
            format,
            query_time_ms,
            index.manifest(),
        ))
    }
}
