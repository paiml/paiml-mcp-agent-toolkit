// Tests for agent_context_tools
// Split from agent_context_tools.rs for maintainability

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_query_code_schema() {
        let schema = QueryCodeTool::schema();
        assert_eq!(schema["name"], "pmat_query_code");
        assert!(schema["parameters"]["properties"]["query"].is_object());
        assert_eq!(schema["parameters"]["required"], json!(["query"]));
    }

    #[test]
    fn test_get_function_schema() {
        let schema = GetFunctionTool::schema();
        assert_eq!(schema["name"], "pmat_get_function");
        assert!(schema["parameters"]["properties"]["function_id"].is_object());
        assert_eq!(schema["parameters"]["required"], json!(["function_id"]));
    }

    #[test]
    fn test_find_similar_schema() {
        let schema = FindSimilarTool::schema();
        assert_eq!(schema["name"], "pmat_find_similar");
        assert!(schema["parameters"]["properties"]["function_id"].is_object());
        assert_eq!(schema["parameters"]["required"], json!(["function_id"]));
    }

    /// REGRESSION: `min_grade` was validated by nobody.
    ///
    /// The schema declared `enum: [A, B, C, D, F]` and the filter underneath
    /// simply failed to match anything it did not understand, so
    /// `min_grade: "Z"` and `min_grade: ""` both came back `total: 0` — the
    /// same answer as a query with genuinely no matches. A typo was
    /// indistinguishable from an empty result set.
    #[test]
    fn test_min_grade_out_of_enum_is_rejected_not_silently_empty() {
        for bad in ["Z", "", "  ", "A++", "E", "grade A", "1"] {
            let err = validate_min_grade(bad)
                .expect_err("an out-of-enum min_grade must be rejected, not silently return zero");
            assert!(
                err.is_invalid_params(),
                "{bad:?} is the caller's mistake: {err:?}"
            );
            assert!(
                err.message().contains("Invalid min_grade"),
                "the message must name the offending argument: {err}"
            );
        }
    }

    /// The other half of the same contract: everything the schema advertises
    /// must be accepted. A validator that rejected `A-` would trade a
    /// silent-zero for a false rejection.
    #[test]
    fn test_every_advertised_min_grade_is_accepted() {
        let advertised = min_grade_enum();
        assert_eq!(
            advertised.len(),
            11,
            "all eleven grades, not the five-letter table: {advertised:?}"
        );
        for grade in &advertised {
            assert!(
                validate_min_grade(grade).is_ok(),
                "the schema advertises {grade:?} but the validator rejects it"
            );
        }
    }

    /// `min_grade: "a"` and `min_grade: "A+"` already worked before any
    /// validation existed, and the CLI's `--min-grade` accepts both, so the
    /// deliberate decision is to keep them — being stricter than the CLI would
    /// swap a silent-zero for a surface-to-surface contradiction. The schema
    /// says "case-insensitive" and lists the modifier grades so this is
    /// documented rather than accidental.
    #[test]
    fn test_case_insensitivity_and_modifier_grades_are_supported_deliberately() {
        for accepted in ["a", "f", "a+", "A+", "b-", "C-"] {
            assert!(
                validate_min_grade(accepted).is_ok(),
                "{accepted:?} worked before validation and must keep working"
            );
        }
        let schema = QueryCodeTool::schema();
        let advertised = &schema["parameters"]["properties"]["min_grade"];
        assert_eq!(
            advertised["enum"],
            json!(min_grade_enum()),
            "the schema must list exactly what the validator accepts"
        );
        assert!(
            advertised["description"]
                .as_str()
                .unwrap_or_default()
                .contains("Case-insensitive"),
            "case-insensitivity is a supported behaviour, so it must be documented: {advertised}"
        );
    }

    /// The advertised schema is served from `mcp_tool_schemas/*.json` (build.rs
    /// codegen), NOT from `QueryCodeTool::schema()`. Two hand-written copies of
    /// one enum is how the five-letter table survived; assert they agree.
    #[test]
    fn test_generated_manifest_min_grade_enum_matches_the_validator() {
        let info = crate::mcp_pmcp::tool_schemas_generated::tool_info_for("pmat_query_code");
        let advertised = &info.input_schema["properties"]["min_grade"]["enum"];
        assert_eq!(
            *advertised,
            json!(min_grade_enum()),
            "tools/list advertises a different min_grade enum than the validator enforces"
        );
    }

    #[test]
    fn test_index_stats_schema() {
        let schema = IndexStatsTool::schema();
        assert_eq!(schema["name"], "pmat_index_stats");
        assert!(schema["parameters"]["properties"]["rebuild"].is_object());
    }

    #[test]
    fn test_all_tool_names() {
        assert_eq!(QueryCodeTool::schema()["name"], "pmat_query_code");
        assert_eq!(GetFunctionTool::schema()["name"], "pmat_get_function");
        assert_eq!(FindSimilarTool::schema()["name"], "pmat_find_similar");
        assert_eq!(IndexStatsTool::schema()["name"], "pmat_index_stats");
    }

    #[test]
    fn test_parse_function_id_valid() {
        let (file, func) = parse_function_id("src/handlers/auth.rs::handle_login").unwrap();
        assert_eq!(file, "src/handlers/auth.rs");
        assert_eq!(func, "handle_login");
    }

    #[test]
    fn test_parse_function_id_nested() {
        let (file, func) = parse_function_id("src/foo/bar.rs::baz::qux").unwrap();
        assert_eq!(file, "src/foo/bar.rs::baz");
        assert_eq!(func, "qux");
    }

    #[test]
    fn test_parse_function_id_invalid_no_separator() {
        let result = parse_function_id("no_separator");
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.message().contains("Invalid function_id format"));
        // A malformed ID is the caller's, so it must carry the variant that
        // becomes -32602 rather than -32603.
        assert!(err.is_invalid_params(), "got: {err:?}");
    }

    #[test]
    fn test_parse_function_id_invalid_empty_parts() {
        let result = parse_function_id("::function_only");
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_index_manager_new() {
        let manager = IndexManager::new(PathBuf::from("/tmp/test"));
        let guard = manager.index.read().await;
        assert!(guard.is_none());
    }

    /// A `QueryResult` carrying a source body, built through serde so the test
    /// does not have to name every field of the struct.
    fn query_result_with_source() -> crate::services::agent_context::QueryResult {
        serde_json::from_value(json!({
            "file_path": "src/workflow/recovery.rs",
            "function_name": "handle_error",
            "signature": "fn handle_error()",
            "doc_comment": null,
            "start_line": 1,
            "end_line": 3,
            "language": "rust",
            "tdg_score": 1.0,
            "tdg_grade": "A",
            "complexity": 1,
            "big_o": "O(1)",
            "satd_count": 0,
            "loc": 3,
            "relevance_score": 1.0,
            "source": "fn handle_error() {\n    todo!()\n}"
        }))
        .expect("QueryResult fixture must deserialize")
    }

    /// `include_source` was parsed into a discarded `_include_source`, so
    /// `pmat_get_function` returned the whole body even when the caller asked
    /// it not to — the flag was documentation for behaviour the tool lacked.
    #[test]
    fn test_get_function_response_omits_source_when_not_requested() {
        let result = query_result_with_source();

        let with = super::build_get_function_response(
            "src/workflow/recovery.rs::handle_error",
            &result,
            true,
        );
        assert!(
            with["source"].is_string(),
            "include_source: true must return the body"
        );

        let without = super::build_get_function_response(
            "src/workflow/recovery.rs::handle_error",
            &result,
            false,
        );
        assert!(
            without.get("source").is_none(),
            "include_source: false must not return the body, got: {without}"
        );
        // Everything else is unaffected by the flag.
        assert_eq!(without["name"], "handle_error");
        assert_eq!(without["quality"]["grade"], "A");
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod argument_validation_tests {
    //! REGRESSION: the bounds were enforced at ONE end.
    //!
    //! `{"limit": 9999}` was refused with "Limit exceeds maximum of 100", while
    //!
    //! ```text
    //! {"query":"x","limit":-1}    -> 10 results
    //! {"query":"x","limit":2.5}   -> 10 results
    //! {"query":"x","limit":"10"}  -> 10 results
    //! ```
    //!
    //! all came back as a perfectly ordinary default page, because
    //! `params["limit"].as_u64().unwrap_or(10)` cannot tell "the caller said
    //! nothing" from "the caller said something a `u64` cannot hold". A typo was
    //! again indistinguishable from an intended value — the exact thing the
    //! upper bound was added to prevent — and the same `unwrap_or(default)`
    //! shape sat on every other optional argument of all four tools.
    use super::*;

    /// A tiny indexable tree, so the ACCEPT half of each test exercises the
    /// whole `execute` path rather than stopping at validation.
    fn indexable_dir() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("lib.rs"),
            "/// Handles an error.\npub fn handle_error(x: i32) -> i32 {\n    if x > 0 { 1 } else { 0 }\n}\n",
        )
        .expect("write fixture");
        dir
    }

    fn query_tool(dir: &tempfile::TempDir) -> QueryCodeTool {
        QueryCodeTool::new(Arc::new(IndexManager::new(dir.path().to_path_buf())))
    }

    /// Values no schema in this file admits: below the minimum, fractional, the
    /// right number wearing quotes, a bool, a container.
    fn bad_integers() -> Vec<Value> {
        vec![
            json!(-1),
            json!(0),
            json!(2.5),
            json!("10"),
            json!(true),
            json!([10]),
            json!({"n": 10}),
        ]
    }

    fn assert_rejected(err: &ToolError, key: &str) {
        assert!(
            err.is_invalid_params(),
            "a bad {key} is the CALLER's mistake (-32602), not ours: {err:?}"
        );
        assert!(
            err.message().contains(key),
            "the message must name the offending argument {key}: {err}"
        );
    }

    #[tokio::test]
    async fn out_of_range_and_non_numeric_limit_are_rejected_not_defaulted() {
        let dir = indexable_dir();
        let tool = query_tool(&dir);

        for bad in bad_integers().into_iter().chain([json!(101), json!(9999)]) {
            let err = tool
                .execute(json!({"query": "error", "limit": bad}))
                .await
                .expect_err(&format!(
                    "limit {bad} must be rejected, not defaulted to 10"
                ));
            assert_rejected(&err, "limit");
        }
    }

    /// A silently dropped `max_complexity` is worse than a silently defaulted
    /// `limit`: the caller asked for a FILTER and got the unfiltered set back,
    /// with nothing in the payload to say the filter never ran.
    #[tokio::test]
    async fn out_of_range_and_non_numeric_max_complexity_are_rejected_not_dropped() {
        let dir = indexable_dir();
        let tool = query_tool(&dir);

        for bad in bad_integers() {
            let err = tool
                .execute(json!({"query": "error", "max_complexity": bad}))
                .await
                .expect_err(&format!(
                    "max_complexity {bad} must be rejected, not silently dropped"
                ));
            assert_rejected(&err, "max_complexity");
        }
    }

    /// `include_source: "false"` read as the default — for `pmat_get_function`
    /// that default is `true`, so a JSON-typing slip returned the whole body a
    /// caller had explicitly tried to keep out of their context window.
    #[tokio::test]
    async fn non_boolean_flags_are_rejected_not_defaulted() {
        let dir = indexable_dir();
        let manager = Arc::new(IndexManager::new(dir.path().to_path_buf()));

        for bad in [json!("false"), json!("true"), json!(0), json!(1), json!([])] {
            let err = QueryCodeTool::new(manager.clone())
                .execute(json!({"query": "error", "include_source": bad}))
                .await
                .expect_err(&format!("include_source {bad} must be rejected"));
            assert_rejected(&err, "include_source");

            let err = GetFunctionTool::new(manager.clone())
                .execute(json!({"function_id": "lib.rs::handle_error", "include_source": bad}))
                .await
                .expect_err(&format!("include_source {bad} must be rejected"));
            assert_rejected(&err, "include_source");

            let err = IndexStatsTool::new(manager.clone())
                .execute(json!({"rebuild": bad}))
                .await
                .expect_err(&format!("rebuild {bad} must be rejected"));
            assert_rejected(&err, "rebuild");
        }
    }

    /// A non-string `min_grade` skipped `validate_min_grade` entirely, so the
    /// validation added for `"Z"` never saw `123` at all.
    #[tokio::test]
    async fn non_string_filters_are_rejected_not_ignored() {
        let dir = indexable_dir();
        let tool = query_tool(&dir);

        for key in ["min_grade", "language", "path_pattern"] {
            for bad in [json!(123), json!(true), json!(["A"])] {
                let err = tool
                    .execute(json!({"query": "error", key: bad}))
                    .await
                    .expect_err(&format!("{key} {bad} must be rejected, not ignored"));
                assert_rejected(&err, key);
            }
        }
    }

    /// `pmat_find_similar` carried the same pair of half-bounds.
    #[tokio::test]
    async fn find_similar_bounds_are_enforced_at_both_ends() {
        let dir = indexable_dir();
        let tool = FindSimilarTool::new(Arc::new(IndexManager::new(dir.path().to_path_buf())));
        let id = json!("lib.rs::handle_error");

        for bad in bad_integers().into_iter().chain([json!(21)]) {
            let err = tool
                .execute(json!({"function_id": id, "limit": bad}))
                .await
                .expect_err(&format!("limit {bad} must be rejected"));
            assert_rejected(&err, "limit");
        }

        for bad in [json!(-0.1), json!(1.1), json!("high"), json!(true)] {
            let err = tool
                .execute(json!({"function_id": id, "min_similarity": bad}))
                .await
                .expect_err(&format!("min_similarity {bad} must be rejected"));
            assert_rejected(&err, "min_similarity");
        }
    }

    /// The other half of the contract. Without this, "reject everything" would
    /// pass every test above: an ABSENT key, and an explicit `null` (how every
    /// other pmat tool's `#[serde(default)] Option<T>` spells "unset"), still
    /// mean "use the default", and every in-range value is still accepted.
    #[tokio::test]
    async fn absent_null_and_in_range_arguments_are_still_accepted() {
        let dir = indexable_dir();
        let tool = query_tool(&dir);

        for good in [
            json!({"query": "error"}),
            json!({"query": "error", "limit": null, "max_complexity": null}),
            json!({"query": "error", "limit": 1}),
            json!({"query": "error", "limit": 100, "max_complexity": 100}),
            json!({"query": "error", "include_source": true, "min_grade": "A-"}),
            json!({"query": "error", "language": "rust", "path_pattern": "lib"}),
        ] {
            tool.execute(good.clone())
                .await
                .unwrap_or_else(|e| panic!("{good} is a legal call and must succeed: {e}"));
        }
    }

    /// GH-2157: `IndexManager::get_index()` must return a shared `Arc` instead
    /// of deep-cloning the entire index on every MCP call.
    #[tokio::test]
    async fn index_manager_get_index_returns_shared_arc_ptr_eq() {
        let dir = indexable_dir();
        let manager = IndexManager::new(dir.path().to_path_buf());
        let first = manager.get_index().await.expect("first get_index succeeds");
        let second = manager.get_index().await.expect("second get_index succeeds");
        assert!(
            Arc::ptr_eq(&first, &second),
            "repeated get_index() calls must share the same Arc without deep cloning"
        );
    }

    /// GH-2157: `pmat_query_code` supports `project_path` for subdirectories within
    /// `project_root` and rejects paths outside the configured workspace root.
    #[tokio::test]
    async fn query_code_supports_confined_project_path_and_rejects_outside() {
        let server_dir = indexable_dir();
        let sub_dir = server_dir.path().join("subcrate");
        std::fs::create_dir_all(&sub_dir).expect("mkdir subcrate");
        std::fs::write(
            sub_dir.join("sub.rs"),
            "pub fn unique_subworkspace_symbol() -> u32 { 42 }\n",
        )
        .expect("write sub.rs");

        let outside_dir = tempfile::tempdir().expect("outside tempdir");
        std::fs::write(
            outside_dir.path().join("outside.rs"),
            "pub fn forbidden_outside_symbol() -> u32 { 99 }\n",
        )
        .expect("write outside.rs");

        let tool = query_tool(&server_dir);

        // (a) Subdirectory inside project_root is accepted (absolute and relative).
        let resp = tool
            .execute(json!({
                "query": "unique_subworkspace_symbol",
                "project_path": sub_dir.to_str().expect("utf8 path")
            }))
            .await
            .expect("query against subdirectory project_path must succeed");
        let results = resp["results"].as_array().expect("results array");
        assert!(
            results
                .iter()
                .any(|r| r["name"] == "unique_subworkspace_symbol"),
            "expected symbol from subcrate project_path, got: {resp}"
        );

        let rel_resp = tool
            .execute(json!({
                "query": "unique_subworkspace_symbol",
                "project_path": "subcrate"
            }))
            .await
            .expect("relative subdirectory project_path must succeed");
        assert!(
            rel_resp["results"]
                .as_array()
                .expect("results array")
                .iter()
                .any(|r| r["name"] == "unique_subworkspace_symbol"),
            "expected symbol from relative subcrate project_path, got: {rel_resp}"
        );

        // (b) Path outside project_root (sibling tempdir, /tmp, `..` traversal, and nonexistent)
        // is rejected hermetically (independent of ambient PMAT_ALLOWED_WORKSPACES) with the same
        // uniform confinement error so host path existence cannot be probed.
        for outside in [
            outside_dir.path().to_str().expect("utf8 path"),
            "/tmp",
            "..",
            "subcrate/../..",
            "/nonexistent/pmat-gh-2157-workspace-dir",
        ] {
            let err = parse_project_path_with_allowed(
                &json!({ "project_path": outside }),
                server_dir.path(),
                &[],
            )
            .expect_err(&format!("outside project_path {outside:?} must be rejected"));
            assert_rejected(&err, "project_path");
            assert!(
                err.message()
                    .contains("project_path must be an existing directory within the configured workspace root"),
                "expected uniform confinement message for {outside:?}, got: {err}"
            );
        }

        // Platform-native path list parsing (std::env::split_paths) resolves allowed roots.
        let canonical_outside = std::fs::canonicalize(outside_dir.path()).expect("canonicalize");
        let joined = std::env::join_paths([outside_dir.path()]).expect("join_paths");
        assert_eq!(parse_allowed_workspaces_os(&joined), vec![canonical_outside.clone()]);

        // Explicitly allowed external root succeeds via parse_project_path_with_allowed.
        let allowed = parse_project_path_with_allowed(
            &json!({"project_path": outside_dir.path().to_str().expect("utf8")}),
            server_dir.path(),
            std::slice::from_ref(&canonical_outside),
        )
        .expect("explicitly allowed external workspace must succeed");
        assert_eq!(allowed, Some(canonical_outside));

        // get_index_for on an unindexed subdirectory must NOT litter .pmat/ on disk
        // and must NOT merge sibling repos outside the requested path.
        let sub_dir = server_dir.path().join("readonly_sub");
        std::fs::create_dir_all(&sub_dir).expect("mkdir readonly_sub");
        std::fs::write(sub_dir.join("lib.rs"), "pub fn sub_only_fn() -> i32 { 1 }\n").expect("write");
        let sub_mgr = IndexManager::new(server_dir.path().to_path_buf());
        let idx = sub_mgr.get_index_for(&sub_dir).await.expect("get_index_for");
        assert!(
            !sub_dir.join(".pmat").exists(),
            "get_index_for must not create .pmat/ inside unindexed subdirectories"
        );
        assert!(
            idx.functions.iter().any(|f| f.function_name == "sub_only_fn"),
            "in-memory index should contain sub_only_fn"
        );

        // Production modules named test_utils.rs / test_generator.rs are not treated as test files.
        assert!(!crate::services::agent_context::query::is_test_file_path_for_test("src/test_utils.rs"));
        assert!(!crate::services::agent_context::query::is_test_file_path_for_test("src/test_generator.rs"));
        assert!(crate::services::agent_context::query::is_test_file_path_for_test("src/foo_tests.rs"));
    }

    /// GH-2157: `pmat_get_function` and `pmat_find_similar` accept the same confined
    /// `project_path` parameter as `pmat_query_code` so sub-workspace function IDs resolve.
    #[tokio::test]
    async fn get_function_and_find_similar_support_confined_project_path() {
        let server_dir = indexable_dir();
        let sub_dir = server_dir.path().join("pkg_a");
        std::fs::create_dir_all(&sub_dir).expect("mkdir pkg_a");
        std::fs::write(
            sub_dir.join("billing.rs"),
            "/// Computes invoice subtotal with tax.\n\
             pub fn compute_invoice_total(price: u64, tax: u64) -> u64 { price + tax }\n\
             /// Computes receipt subtotal with tax.\n\
             pub fn compute_receipt_total(price: u64, tax: u64) -> u64 { price + tax }\n",
        )
        .expect("write billing.rs");

        let manager = Arc::new(IndexManager::new(server_dir.path().to_path_buf()));
        let get_tool = GetFunctionTool::new(Arc::clone(&manager));
        let sim_tool = FindSimilarTool::new(Arc::clone(&manager));
        let sub_str = sub_dir.to_str().expect("utf8 path");

        let got = get_tool
            .execute(json!({
                "function_id": "billing.rs::compute_invoice_total",
                "project_path": sub_str
            }))
            .await
            .expect("pmat_get_function with sub-workspace project_path must succeed");
        assert_eq!(got["name"], "compute_invoice_total");

        let sim = sim_tool
            .execute(json!({
                "function_id": "billing.rs::compute_invoice_total",
                "project_path": sub_str,
                "min_similarity": 0.0
            }))
            .await
            .expect("pmat_find_similar with sub-workspace project_path must succeed");
        assert!(
            sim["similar_functions"]
                .as_array()
                .expect("similar_functions array")
                .iter()
                .any(|r| r["name"] == "compute_receipt_total"),
            "expected similar function from sub-workspace, got: {sim}"
        );

        // Outside project_path is rejected identically on both tools.
        let err_get = get_tool
            .execute(json!({
                "function_id": "billing.rs::compute_invoice_total",
                "project_path": "/tmp"
            }))
            .await
            .expect_err("pmat_get_function must reject outside project_path");
        assert_rejected(&err_get, "project_path");

        let err_sim = sim_tool
            .execute(json!({
                "function_id": "billing.rs::compute_invoice_total",
                "project_path": "/tmp"
            }))
            .await
            .expect_err("pmat_find_similar must reject outside project_path");
        assert_rejected(&err_sim, "project_path");

        // Generated schemas advertise project_path on both tools.
        for tool_name in ["pmat_get_function", "pmat_find_similar"] {
            let info = crate::mcp_pmcp::tool_schemas_generated::tool_info_for(tool_name);
            assert!(
                info.input_schema["properties"]["project_path"].is_object(),
                "{tool_name} generated schema must include project_path"
            );
        }
    }

    /// GH-2157: `IndexManager::workspace_indexes` returns shared `Arc` on cache hit,
    /// replaces the `Arc` on `rebuild_index_for`, and bounds cache size via LRU eviction.
    #[tokio::test]
    async fn index_manager_workspace_cache_hit_rebuild_and_lru_bound() {
        let server_dir = indexable_dir();
        let manager = IndexManager::new(server_dir.path().to_path_buf());

        let sub_a = server_dir.path().join("ws_a");
        std::fs::create_dir_all(&sub_a).expect("mkdir ws_a");
        std::fs::write(sub_a.join("a.rs"), "pub fn alpha() -> u32 { 1 }\n").expect("write a.rs");

        // (a) Cache hit returns Arc::ptr_eq.
        let first = manager.get_index_for(&sub_a).await.expect("first load");
        let second = manager.get_index_for(&sub_a).await.expect("cache hit");
        assert!(
            Arc::ptr_eq(&first, &second),
            "repeated get_index_for() calls must return the same cached Arc"
        );

        // (b) rebuild_index_for replaces the cached Arc (not ptr_eq).
        let rebuilt = manager.rebuild_index_for(&sub_a).await.expect("rebuild");
        assert!(
            !Arc::ptr_eq(&first, &rebuilt),
            "rebuild_index_for() must replace the cached Arc with a newly built index"
        );
        let after_rebuild = manager.get_index_for(&sub_a).await.expect("post-rebuild hit");
        assert!(
            Arc::ptr_eq(&rebuilt, &after_rebuild),
            "subsequent get_index_for() must serve the rebuilt Arc"
        );

        // (c) LRU eviction bounds workspace_indexes.len() <= MAX_WORKSPACE_INDEXES.
        for i in 0..(MAX_WORKSPACE_INDEXES + 3) {
            let ws = server_dir.path().join(format!("ws_{i}"));
            std::fs::create_dir_all(&ws).expect("mkdir ws");
            std::fs::write(
                ws.join("lib.rs"),
                format!("pub fn worker_{i}() -> usize {{ {i} }}\n"),
            )
            .expect("write ws lib.rs");
            manager.get_index_for(&ws).await.expect("load ws index");
            let len = manager.workspace_cache_len().await;
            assert!(
                len <= MAX_WORKSPACE_INDEXES,
                "workspace cache grew to {len}, exceeding MAX_WORKSPACE_INDEXES ({MAX_WORKSPACE_INDEXES})"
            );
        }
        assert_eq!(manager.workspace_cache_len().await, MAX_WORKSPACE_INDEXES);
    }

    /// GH-2157: `pmat_query_code` supports `format: "compact"` and `format: "files_only"`.
    #[tokio::test]
    async fn query_code_supports_compact_and_files_only_formats() {
        let dir = indexable_dir();
        let tool = query_tool(&dir);

        let compact = tool
            .execute(json!({"query": "handle_error", "format": "compact"}))
            .await
            .expect("compact format succeeds");
        let compact_results = compact["results"].as_array().expect("results array");
        assert!(!compact_results.is_empty(), "compact must return matches");
        assert!(compact_results[0]["lines"].is_array());
        assert!(compact_results[0].get("quality").is_none());

        let files_only = tool
            .execute(json!({"query": "handle_error", "format": "files_only"}))
            .await
            .expect("files_only format succeeds");
        let files = files_only["files"].as_array().expect("files array");
        assert!(!files.is_empty(), "files_only must return matching files");
        assert!(files_only.get("results").is_none());

        let err = tool
            .execute(json!({"query": "handle_error", "format": "xml"}))
            .await
            .expect_err("unknown format must be rejected");
        assert_rejected(&err, "format");
    }

    /// GH-2157: `pmat_query_code` supports `exclude_tests: true` to filter out
    /// test files and test functions.
    #[tokio::test]
    async fn query_code_exclude_tests_filters_test_files_and_functions() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("src")).expect("mkdir src");
        std::fs::create_dir_all(dir.path().join("tests")).expect("mkdir tests");
        std::fs::write(
            dir.path().join("src/widget.rs"),
            "pub fn render_widget_alpha() -> u32 { 1 }\n\
             #[test]\n\
             fn test_render_widget_alpha() { assert_eq!(render_widget_alpha(), 1); }\n",
        )
        .expect("write src/widget.rs");
        std::fs::write(
            dir.path().join("tests/widget_integration.rs"),
            "pub fn helper_render_widget_alpha() -> u32 { 2 }\n",
        )
        .expect("write tests/widget_integration.rs");

        let tool = query_tool(&dir);
        let resp = tool
            .execute(json!({
                "query": "render_widget_alpha",
                "exclude_tests": true
            }))
            .await
            .expect("exclude_tests query succeeds");

        let results = resp["results"].as_array().expect("results array");
        assert!(
            results.iter().any(|r| r["name"] == "render_widget_alpha"),
            "production function must remain: {resp}"
        );
        assert!(
            !results
                .iter()
                .any(|r| r["name"] == "test_render_widget_alpha"),
            "test_ function must be excluded: {resp}"
        );
        assert!(
            !results
                .iter()
                .any(|r| r["file_path"].as_str().unwrap_or("").starts_with("tests/")),
            "tests/ file must be excluded: {resp}"
        );
    }

    /// GH-2157: `exclude_tests` produces identical results whether `include_source` is
    /// `true` or `false`, and does NOT falsely drop production functions whose body
    /// mentions `"#[test]"` or `"#[cfg(test)]"` inside a string literal.
    #[tokio::test]
    async fn query_code_exclude_tests_include_source_parity_and_no_string_literal_false_positive() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("src")).expect("mkdir src");
        std::fs::write(
            dir.path().join("src/analyzer.rs"),
            "pub fn inspect_marker_gamma(src: &str) -> bool {\n\
                 src.contains(\"#[test]\") || src.contains(\"#[cfg(test)]\")\n\
             }\n\
             #[test]\n\
             fn checks_marker_gamma_behavior() {\n\
                 assert!(inspect_marker_gamma(\"#[test]\"));\n\
             }\n\
             #[test]\n\
             fn test_marker_gamma_prefix() {\n\
                 assert!(inspect_marker_gamma(\"#[cfg(test)]\"));\n\
             }\n",
        )
        .expect("write src/analyzer.rs");

        let tool = query_tool(&dir);
        let without_source = tool
            .execute(json!({
                "query": "marker_gamma",
                "exclude_tests": true,
                "include_source": false
            }))
            .await
            .expect("exclude_tests with include_source=false succeeds");
        let with_source = tool
            .execute(json!({
                "query": "marker_gamma",
                "exclude_tests": true,
                "include_source": true
            }))
            .await
            .expect("exclude_tests with include_source=true succeeds");

        let names_without: Vec<&str> = without_source["results"]
            .as_array()
            .expect("results")
            .iter()
            .filter_map(|r| r["name"].as_str())
            .collect();
        let names_with: Vec<&str> = with_source["results"]
            .as_array()
            .expect("results")
            .iter()
            .filter_map(|r| r["name"].as_str())
            .collect();

        assert_eq!(
            names_without, names_with,
            "exclude_tests must behave identically regardless of include_source"
        );
        assert!(
            names_without.contains(&"inspect_marker_gamma"),
            "production function mentioning \"#[test]\" in a string literal must NOT be dropped: {names_without:?}"
        );
        assert!(
            !names_without.contains(&"test_marker_gamma_prefix"),
            "test_ function must be excluded: {names_without:?}"
        );
        assert!(
            !names_without.contains(&"checks_marker_gamma_behavior"),
            "#[test] attributed function without test_ prefix must be excluded: {names_without:?}"
        );
    }

    /// GH-2157: `exclude_tests: true` filters before applying `limit`, so even when
    /// `limit = 100` and test density is high (>100 indexed test functions), all 100
    /// non-test results are returned without truncation.
    #[tokio::test]
    async fn query_code_exclude_tests_returns_full_limit_under_high_test_density() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("src")).expect("mkdir src");

        let mut prod_src = String::new();
        for i in 0..100 {
            prod_src.push_str(&format!(
                "pub fn prod_dense_delta_{i}(x: usize) -> usize {{ x + {i} }}\n"
            ));
        }
        std::fs::write(dir.path().join("src/dense.rs"), prod_src).expect("write src/dense.rs");

        // `src/tests.rs` is indexed by AgentContextIndex::build, so the index
        // genuinely holds 120 test-file functions alongside the 100 production functions.
        let mut test_src = String::new();
        for i in 0..120 {
            test_src.push_str(&format!(
                "pub fn helper_dense_delta_{i}(x: usize) -> usize {{ x + {i} }}\n"
            ));
        }
        std::fs::write(dir.path().join("src/tests.rs"), test_src).expect("write src/tests.rs");

        let tool = query_tool(&dir);

        // Sanity check (anti-vacuity): without exclude_tests, test-file functions appear.
        let unfiltered = tool
            .execute(json!({
                "query": "dense_delta",
                "limit": 100,
                "exclude_tests": false
            }))
            .await
            .expect("unfiltered query succeeds");
        assert!(
            unfiltered["results"]
                .as_array()
                .expect("results")
                .iter()
                .any(|r| r["file_path"].as_str() == Some("src/tests.rs")),
            "expected src/tests.rs entries in unfiltered query so exclude_tests is non-vacuous"
        );

        let resp = tool
            .execute(json!({
                "query": "dense_delta",
                "limit": 100,
                "exclude_tests": true
            }))
            .await
            .expect("high-density exclude_tests query succeeds");

        let results = resp["results"].as_array().expect("results array");
        assert_eq!(
            results.len(),
            100,
            "must return full limit=100 non-test results without pre-filter truncation, got {}",
            results.len()
        );
        assert!(
            results
                .iter()
                .all(|r| r["file_path"].as_str() == Some("src/dense.rs")),
            "every returned result must be a non-test function"
        );
    }
}
