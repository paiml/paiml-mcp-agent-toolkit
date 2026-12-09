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
    #[serial_test::serial(pmat_allowed_workspaces)]
    async fn get_function_and_find_similar_support_confined_project_path() {
        // `execute` reads the ambient PMAT_ALLOWED_WORKSPACES; pin it empty so the
        // "/tmp is rejected" assertions below cannot depend on the host environment.
        let _env = AllowedWorkspacesEnv::set(None);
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

    /// Push `path`'s modification time a clear minute into the future so change
    /// detection never depends on filesystem timestamp granularity.
    fn bump_mtime(path: &std::path::Path) {
        let future = SystemTime::now() + std::time::Duration::from_secs(60);
        // Read-only handle: works for files and for directories (`context.idx/`).
        std::fs::File::open(path)
            .and_then(|f| f.set_modified(future))
            .expect("set mtime");
    }

    /// GH-2157 review: for a PRE-INDEXED subdirectory `load_with_incremental_update`
    /// re-saves `.pmat/context.idx`/`context.db`. The cached marker must be taken
    /// AFTER that save, or every call sees a newer marker on disk and rebuilds
    /// (the cache never hits). Also proves an external refresh is still noticed.
    #[tokio::test]
    async fn get_index_for_pre_indexed_subdirectory_hits_cache_and_sees_external_refresh() {
        let server_dir = indexable_dir();
        let sub = server_dir.path().join("pre_indexed");
        std::fs::create_dir_all(&sub).expect("mkdir pre_indexed");
        std::fs::write(sub.join("lib.rs"), "pub fn pre_indexed_fn() -> u32 { 1 }\n")
            .expect("write lib.rs");
        let index_path = sub.join(".pmat/context.idx");
        build_and_save_index(&sub, &index_path).expect("pre-index the subdirectory");
        assert!(index_path.exists(), "fixture must be pre-indexed");

        let manager = IndexManager::new(server_dir.path().to_path_buf());
        let first = manager.get_index_for(&sub).await.expect("first call");
        let second = manager.get_index_for(&sub).await.expect("second call");
        assert!(
            Arc::ptr_eq(&first, &second),
            "second get_index_for on a pre-indexed subdirectory must hit the cache"
        );

        // An external refresh of the on-disk index must still invalidate the entry
        // (a directory mtime bump: the loader only cross-checks context.db against the manifest).
        bump_mtime(&index_path);
        let third = manager.get_index_for(&sub).await.expect("third call");
        assert!(
            !Arc::ptr_eq(&second, &third),
            "a newer on-disk index must be reloaded, not served from the stale cache entry"
        );
    }

    /// GH-2157 review round 6: a PRE-INDEXED subdirectory was revalidated only by
    /// its `.pmat/` marker, which a source edit never touches, so the cached entry
    /// kept serving the pre-edit index. Source edits must now be seen, and an
    /// unchanged tree must keep sharing the cached `Arc`.
    #[tokio::test]
    async fn get_index_for_pre_indexed_subdirectory_sees_source_edits() {
        let server_dir = indexable_dir();
        let sub = server_dir.path().join("pre_indexed_edit");
        std::fs::create_dir_all(&sub).expect("mkdir pre_indexed_edit");
        std::fs::write(sub.join("lib.rs"), "pub fn before_edit_fn() -> u32 { 1 }\n")
            .expect("write lib.rs");
        build_and_save_index(&sub, &sub.join(".pmat/context.idx")).expect("pre-index");
        let has = |idx: &AgentContextIndex, name: &str| {
            idx.functions.iter().any(|f| f.function_name == name)
        };

        let manager = IndexManager::new(server_dir.path().to_path_buf());
        let first = manager.get_index_for(&sub).await.expect("first");
        assert!(has(&first, "before_edit_fn"));
        let unchanged = manager.get_index_for(&sub).await.expect("unchanged");
        assert!(Arc::ptr_eq(&first, &unchanged), "unchanged tree must hit the cache");

        std::fs::write(sub.join("lib.rs"), "pub fn after_edit_fn() -> u32 { 2 }\n")
            .expect("edit lib.rs");
        bump_mtime(&sub.join("lib.rs"));
        let edited = manager.get_index_for(&sub).await.expect("after edit");
        assert!(
            has(&edited, "after_edit_fn") && !has(&edited, "before_edit_fn"),
            "a source edit in a pre-indexed workspace must be seen"
        );
        let settled = manager.get_index_for(&sub).await.expect("settled");
        assert!(Arc::ptr_eq(&edited, &settled), "settles back onto the cache");
    }

    /// GH-2157 review: an UNINDEXED workspace has no on-disk marker (it is built
    /// in memory and never persisted), so marker comparison read `None == None`
    /// forever and source edits were never seen. The entry is now revalidated
    /// against the source tree: unchanged => same `Arc`; edit, add, delete =>
    /// a fresh index.
    #[tokio::test]
    async fn get_index_for_unindexed_workspace_sees_source_edits_adds_and_deletes() {
        let server_dir = indexable_dir();
        let sub = server_dir.path().join("unindexed");
        std::fs::create_dir_all(&sub).expect("mkdir unindexed");
        std::fs::write(sub.join("a.rs"), "pub fn original_name_fn() -> u32 { 1 }\n")
            .expect("write a.rs");
        std::fs::write(sub.join("gone.rs"), "pub fn doomed_fn() -> u32 { 9 }\n")
            .expect("write gone.rs");
        let has = |idx: &AgentContextIndex, name: &str| {
            idx.functions.iter().any(|f| f.function_name == name)
        };

        let manager = IndexManager::new(server_dir.path().to_path_buf());
        let first = manager.get_index_for(&sub).await.expect("first");
        assert!(has(&first, "original_name_fn") && has(&first, "doomed_fn"));
        let unchanged = manager.get_index_for(&sub).await.expect("unchanged");
        assert!(
            Arc::ptr_eq(&first, &unchanged),
            "an unchanged unindexed workspace must keep sharing the cached Arc"
        );
        assert!(!sub.join(".pmat").exists(), "must not persist .pmat/");

        // Edit an existing file.
        std::fs::write(sub.join("a.rs"), "pub fn renamed_after_edit_fn() -> u32 { 2 }\n")
            .expect("edit a.rs");
        bump_mtime(&sub.join("a.rs"));
        let edited = manager.get_index_for(&sub).await.expect("after edit");
        assert!(!Arc::ptr_eq(&first, &edited), "edit must invalidate the entry");
        assert!(has(&edited, "renamed_after_edit_fn") && !has(&edited, "original_name_fn"));

        // Add a file.
        std::fs::write(sub.join("b.rs"), "pub fn freshly_added_fn() -> u32 { 3 }\n")
            .expect("add b.rs");
        let added = manager.get_index_for(&sub).await.expect("after add");
        assert!(!Arc::ptr_eq(&edited, &added), "added file must invalidate the entry");
        assert!(has(&added, "freshly_added_fn"));

        // Delete a file.
        std::fs::remove_file(sub.join("gone.rs")).expect("delete gone.rs");
        let deleted = manager.get_index_for(&sub).await.expect("after delete");
        assert!(!Arc::ptr_eq(&added, &deleted), "deleted file must invalidate the entry");
        assert!(!has(&deleted, "doomed_fn"));

        // And it settles: no further change => the refreshed entry is shared again.
        let settled = manager.get_index_for(&sub).await.expect("settled");
        assert!(Arc::ptr_eq(&deleted, &settled));
        assert!(!sub.join(".pmat").exists(), "must not persist .pmat/");
    }

    /// GH-2157 review round 6: `compact` applies no token budget (it drops fields,
    /// `source` still follows `include_source`), so the schema must not claim one.
    #[test]
    fn query_code_schema_does_not_claim_a_token_budget() {
        let schema = QueryCodeTool::schema();
        let desc = schema["parameters"]["properties"]["format"]["description"]
            .as_str()
            .expect("format description");
        assert!(!desc.contains("budget"), "unsupported claim: {desc}");
        assert!(desc.contains("include_source"), "compact must say source follows include_source: {desc}");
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
    ///
    /// Non-vacuous by construction: the index builder already drops `test_*`
    /// functions and `tests/` files (so those can never reach the filter), hence
    /// the fixture uses the shapes the BUILDER KEEPS and only the query-time
    /// filter can remove: an attribute-marked test without a `test_` name, and a
    /// `src/tests.rs` helper. Each is asserted PRESENT with `exclude_tests: false`
    /// and ABSENT with `exclude_tests: true`.
    #[tokio::test]
    async fn query_code_exclude_tests_filters_test_files_and_functions() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("src")).expect("mkdir src");
        std::fs::create_dir_all(dir.path().join("tests")).expect("mkdir tests");
        std::fs::write(
            dir.path().join("src/widget.rs"),
            "pub fn render_widget_alpha() -> u32 { 1 }\n\
             \n\
             #[test]\n\
             fn checks_render_widget_alpha() { assert_eq!(render_widget_alpha(), 1); }\n\
             \n\
             #[test]\n\
             fn test_render_widget_alpha() { assert_eq!(render_widget_alpha(), 1); }\n",
        )
        .expect("write src/widget.rs");
        std::fs::write(
            dir.path().join("src/tests.rs"),
            "pub fn helper_render_widget_alpha() -> u32 { 2 }\n",
        )
        .expect("write src/tests.rs");
        std::fs::write(
            dir.path().join("tests/widget_integration.rs"),
            "pub fn integration_render_widget_alpha() -> u32 { 3 }\n",
        )
        .expect("write tests/widget_integration.rs");

        // Semantics (review finding): the INDEX keeps attribute-marked tests, so the
        // CLI `pmat query` and `exclude_tests: false` see them; only `exclude_tests: true`
        // removes them, at query time.
        let manager = IndexManager::new(dir.path().to_path_buf());
        let idx = manager.get_index().await.expect("index");
        assert!(
            idx.functions
                .iter()
                .any(|f| f.function_name == "checks_render_widget_alpha"),
            "attribute-marked tests must stay in the index"
        );
        assert!(
            !idx.functions
                .iter()
                .any(|f| f.function_name == "test_render_widget_alpha"),
            "the builder's pre-existing test_ filter is unchanged"
        );

        let tool = query_tool(&dir);
        let names_for = |resp: &Value| -> Vec<String> {
            resp["results"]
                .as_array()
                .expect("results array")
                .iter()
                .filter_map(|r| r["name"].as_str().map(str::to_string))
                .collect()
        };

        let unfiltered = tool
            .execute(json!({"query": "render_widget_alpha", "exclude_tests": false}))
            .await
            .expect("unfiltered query succeeds");
        let all = names_for(&unfiltered);
        for kept in [
            "render_widget_alpha",
            "checks_render_widget_alpha",
            "helper_render_widget_alpha",
        ] {
            assert!(
                all.iter().any(|n| n == kept),
                "{kept} must be PRESENT with exclude_tests:false (anti-vacuity), got {all:?}"
            );
        }

        let filtered = tool
            .execute(json!({"query": "render_widget_alpha", "exclude_tests": true}))
            .await
            .expect("exclude_tests query succeeds");
        let only_prod = names_for(&filtered);
        assert!(
            only_prod.iter().any(|n| n == "render_widget_alpha"),
            "production function must remain: {only_prod:?}"
        );
        for gone in [
            "checks_render_widget_alpha",
            "helper_render_widget_alpha",
            "test_render_widget_alpha",
            "integration_render_widget_alpha",
        ] {
            assert!(
                !only_prod.iter().any(|n| n == gone),
                "{gone} must be ABSENT with exclude_tests:true, got {only_prod:?}"
            );
        }
    }

    /// GH-2157: `exclude_tests` produces identical results whether `include_source` is
    /// `true` or `false`, and does NOT falsely drop production functions whose body
    /// mentions `"#[test]"` or `"#[cfg(test)]"` inside a string literal.
    ///
    /// Non-vacuous: `exclude_tests: false` is asserted to RETURN the attribute-marked
    /// tests (the index builder keeps them), so the filtered run proves removal.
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
             #[tokio::test]\n\
             async fn exercises_marker_gamma_async() {\n\
                 assert!(inspect_marker_gamma(\"#[cfg(test)]\"));\n\
             }\n",
        )
        .expect("write src/analyzer.rs");

        let tool = query_tool(&dir);
        let run = |exclude_tests: bool, include_source: bool| {
            let tool = &tool;
            async move {
                let resp = tool
                    .execute(json!({
                        "query": "marker_gamma",
                        "exclude_tests": exclude_tests,
                        "include_source": include_source
                    }))
                    .await
                    .expect("query succeeds");
                resp["results"]
                    .as_array()
                    .expect("results")
                    .iter()
                    .filter_map(|r| r["name"].as_str().map(str::to_string))
                    .collect::<Vec<String>>()
            }
        };

        let unfiltered = run(false, false).await;
        for name in [
            "inspect_marker_gamma",
            "checks_marker_gamma_behavior",
            "exercises_marker_gamma_async",
        ] {
            assert!(
                unfiltered.iter().any(|n| n == name),
                "{name} must be PRESENT with exclude_tests:false (anti-vacuity): {unfiltered:?}"
            );
        }

        let names_without = run(true, false).await;
        let names_with = run(true, true).await;
        assert_eq!(
            names_without, names_with,
            "exclude_tests must behave identically regardless of include_source"
        );
        assert!(
            names_without.iter().any(|n| n == "inspect_marker_gamma"),
            "production function mentioning \"#[test]\" in a string literal must NOT be dropped: {names_without:?}"
        );
        for gone in ["checks_marker_gamma_behavior", "exercises_marker_gamma_async"] {
            assert!(
                !names_without.iter().any(|n| n == gone),
                "#[test]/#[tokio::test] function {gone} must be excluded: {names_without:?}"
            );
        }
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
        // (Query the helper names directly: with `limit` 100 a broad "dense_delta" query
        // can be filled entirely by production hits and prove nothing.)
        let unfiltered = tool
            .execute(json!({
                "query": "helper_dense_delta",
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

    /// Sets (or clears) `PMAT_ALLOWED_WORKSPACES` for one test and restores the
    /// previous value on drop. Every test that touches the variable, or calls a
    /// tool that reads it, is `#[serial(pmat_allowed_workspaces)]`.
    struct AllowedWorkspacesEnv(Option<std::ffi::OsString>);

    impl AllowedWorkspacesEnv {
        const KEY: &'static str = "PMAT_ALLOWED_WORKSPACES";

        fn set(value: Option<&std::ffi::OsStr>) -> Self {
            let prev = std::env::var_os(Self::KEY);
            match value {
                Some(v) => std::env::set_var(Self::KEY, v),
                None => std::env::remove_var(Self::KEY),
            }
            Self(prev)
        }
    }

    impl Drop for AllowedWorkspacesEnv {
        fn drop(&mut self) {
            match self.0.take() {
                Some(v) => std::env::set_var(Self::KEY, v),
                None => std::env::remove_var(Self::KEY),
            }
        }
    }

    /// GH-2181 review: every other confinement test calls
    /// `parse_project_path_with_allowed` with an explicit slice, so nothing
    /// exercised the production entry point that reads `PMAT_ALLOWED_WORKSPACES`.
    /// Swapping the env read for `&[]` left the suite green.
    #[test]
    #[serial_test::serial(pmat_allowed_workspaces)]
    fn parse_project_path_reads_the_allowed_workspaces_env() {
        let server_dir = indexable_dir();
        let outside_dir = tempfile::tempdir().expect("outside tempdir");
        let canonical_outside = std::fs::canonicalize(outside_dir.path()).expect("canonicalize");
        let params = json!({"project_path": outside_dir.path().to_str().expect("utf8")});

        // Unset: the outside root is rejected.
        let _env = AllowedWorkspacesEnv::set(None);
        let err = parse_project_path(&params, server_dir.path())
            .expect_err("outside root must be rejected when the env is unset");
        assert_rejected(&err, "project_path");

        // Listed in the env: the same call is accepted and canonicalised.
        let joined = std::env::join_paths([outside_dir.path()]).expect("join_paths");
        std::env::set_var(AllowedWorkspacesEnv::KEY, &joined);
        let allowed = parse_project_path(&params, server_dir.path())
            .expect("a root listed in PMAT_ALLOWED_WORKSPACES must be accepted");
        assert_eq!(allowed, Some(canonical_outside));

        // The env widens ONLY to the listed root: a different outside dir is still rejected.
        let other = tempfile::tempdir().expect("other tempdir");
        let err = parse_project_path(
            &json!({"project_path": other.path().to_str().expect("utf8")}),
            server_dir.path(),
        )
        .expect_err("an unlisted outside root must stay rejected");
        assert_rejected(&err, "project_path");
    }

    /// GH-2181 review: the claim is "LRU", but the size bound alone also passes
    /// for an arbitrary eviction. Re-reading the oldest entry must save it, and
    /// the entry that is then least recently used must be the one evicted.
    #[tokio::test]
    async fn workspace_cache_evicts_the_least_recently_used_entry() {
        let server_dir = indexable_dir();
        let manager = IndexManager::new(server_dir.path().to_path_buf());
        let mk = |i: usize| {
            let ws = server_dir.path().join(format!("lru_{i}"));
            std::fs::create_dir_all(&ws).expect("mkdir lru ws");
            std::fs::write(
                ws.join("lib.rs"),
                format!("pub fn lru_worker_{i}() -> usize {{ {i} }}\n"),
            )
            .expect("write lru lib.rs");
            ws
        };
        let mut arcs = Vec::new();
        let mut roots = Vec::new();
        for i in 0..MAX_WORKSPACE_INDEXES {
            let ws = mk(i);
            arcs.push(manager.get_index_for(&ws).await.expect("fill"));
            roots.push(ws);
        }
        assert_eq!(manager.workspace_cache_len().await, MAX_WORKSPACE_INDEXES);

        // Touch the oldest (lru_0): lru_1 becomes the least recently used.
        let touched = manager.get_index_for(&roots[0]).await.expect("touch oldest");
        assert!(Arc::ptr_eq(&touched, &arcs[0]), "touching must be a cache hit");

        // One more workspace overflows the cache by one.
        let extra = mk(MAX_WORKSPACE_INDEXES);
        manager.get_index_for(&extra).await.expect("overflow");
        assert_eq!(manager.workspace_cache_len().await, MAX_WORKSPACE_INDEXES);

        let kept = manager.get_index_for(&roots[0]).await.expect("recheck lru_0");
        assert!(
            Arc::ptr_eq(&kept, &arcs[0]),
            "the recently used entry must survive eviction"
        );
        let evicted = manager.get_index_for(&roots[1]).await.expect("recheck lru_1");
        assert!(
            !Arc::ptr_eq(&evicted, &arcs[1]),
            "the least recently used entry must be the one evicted"
        );
    }

    /// GH-2181 review: a pre-indexed workspace whose manifest carries no
    /// checksums cannot be walked against, and `load_with_incremental_update`
    /// (and the CLI's `try_incremental_update`) serve such an index as is. The
    /// cached path does exactly the same; that exception is pinned here so the
    /// `get_index_for` doc comment and the behaviour cannot drift apart.
    #[tokio::test]
    async fn get_index_for_pre_indexed_without_checksums_is_served_as_is() {
        let server_dir = indexable_dir();
        let sub = server_dir.path().join("no_checksums");
        std::fs::create_dir_all(&sub).expect("mkdir no_checksums");
        std::fs::write(sub.join("lib.rs"), "pub fn legacy_before_fn() -> u32 { 1 }\n")
            .expect("write lib.rs");
        let mut legacy = AgentContextIndex::build(&sub).expect("build");
        legacy.manifest.file_checksums.clear();
        let idx_path = sub.join(".pmat/context.idx");
        crate::utils::pmat_cache_dir::ensure_parent_dir(&idx_path).expect("mkdir .pmat");
        legacy.save(&idx_path).expect("save legacy index");

        let manager = IndexManager::new(server_dir.path().to_path_buf());
        let first = manager.get_index_for(&sub).await.expect("first");
        assert!(
            first.manifest().file_checksums.is_empty(),
            "fixture must really be a checksum-less pre-indexed workspace"
        );
        std::fs::write(sub.join("lib.rs"), "pub fn legacy_after_fn() -> u32 { 2 }\n")
            .expect("edit lib.rs");
        bump_mtime(&sub.join("lib.rs"));
        let second = manager.get_index_for(&sub).await.expect("second");
        assert!(
            Arc::ptr_eq(&first, &second),
            "a checksum-less pre-indexed workspace is served as is, like the loader does"
        );
    }

    /// GH-2181 review: the `exclude_tests` schema text is the advertised contract;
    /// it listed only some of the shapes the code filters.
    #[test]
    fn exclude_tests_schema_documents_every_filtered_shape() {
        let info = crate::mcp_pmcp::tool_schemas_generated::tool_info_for("pmat_query_code");
        let desc = info.input_schema["properties"]["exclude_tests"]["description"]
            .as_str()
            .expect("exclude_tests description");
        for shape in [
            "#[test]",
            "#[tokio::test]",
            "#[rstest]",
            "#[cfg(test)]",
            ".test.ts",
            ".spec.ts",
            ".test.js",
            ".spec.js",
        ] {
            assert!(
                desc.contains(shape),
                "exclude_tests description must name {shape}: {desc}"
            );
            // Each advertised file suffix is really filtered.
            if shape.starts_with('.') {
                assert!(
                    crate::services::agent_context::query::is_test_file_path_for_test(&format!(
                        "src/foo{shape}"
                    )),
                    "{shape} must be treated as a test file"
                );
            }
        }
    }

    /// GH-2157 review round 2: `rebuild_index: true` with a `project_path` that
    /// has no `.pmat/` index must rebuild in memory only, the same no-write rule
    /// `get_index_for` keeps; a pre-indexed workspace is rebuilt and re-saved.
    #[tokio::test]
    async fn rebuild_index_for_never_writes_into_an_unindexed_workspace() {
        let server_dir = indexable_dir();
        let manager = IndexManager::new(server_dir.path().to_path_buf());
        let ext = tempfile::tempdir().expect("external workspace");
        std::fs::write(ext.path().join("lib.rs"), "pub fn ext_fn() -> u32 { 1 }\n")
            .expect("write lib.rs");

        let rebuilt = manager.rebuild_index_for(ext.path()).await.expect("rebuild");
        assert!(
            rebuilt.functions.iter().any(|f| f.function_name == "ext_fn"),
            "the in-memory rebuild must index the workspace"
        );
        assert!(
            !ext.path().join(".pmat").exists(),
            "rebuild_index_for() must not create .pmat/ in an unindexed workspace"
        );

        let index_path = ext.path().join(".pmat/context.idx");
        build_and_save_index(ext.path(), &index_path).expect("pre-index");
        std::fs::write(ext.path().join("lib.rs"), "pub fn ext_fn2() -> u32 { 2 }\n")
            .expect("edit lib.rs");
        bump_mtime(&ext.path().join("lib.rs"));
        let rebuilt = manager.rebuild_index_for(ext.path()).await.expect("rebuild");
        assert!(rebuilt.functions.iter().any(|f| f.function_name == "ext_fn2"));
        let reloaded = AgentContextIndex::load(&index_path).expect("reload saved index");
        assert!(
            reloaded.functions.iter().any(|f| f.function_name == "ext_fn2"),
            "a pre-indexed workspace's rebuild must still be persisted"
        );
    }
}
