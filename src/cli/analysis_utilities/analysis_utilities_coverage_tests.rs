// Fast, isolated TempDir tests for comprehensive & TDG analysis utilities (GH-2666, PR-4).
// Covers comprehensive.rs, comprehensive_runners.rs, tdg_analysis.rs, tdg_helpers.rs, tdg_handler.rs.

use super::*;
use crate::models::tdg::{TDGComponents, TDGScore, TDGSeverity};

fn make_tdg_score(value: f64, severity: TDGSeverity) -> TDGScore {
    TDGScore {
        value,
        components: TDGComponents {
            complexity: 1.0,
            churn: 2.0,
            coupling: 0.5,
            domain_risk: 0.3,
            duplication: 0.2,
            dead_code: 0.0,
        },
        severity,
        percentile: 50.0,
        confidence: 0.9,
    }
}

fn write_demo_rust_project(dir: &Path) {
    let src = dir.join("src");
    std::fs::create_dir_all(&src).expect("mkdir src");
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .expect("cargo toml");
    // Build a function with cyclomatic complexity > 20 + SATD markers
    let mut code = String::from(
        "// TODO: simplify branch table\n// FIXME: tighten bounds\n// HACK: quick fix\n\
         // XXX: audit edge cases\n// REFACTOR: split helper\n// DEPRECATED: old path\n\
         pub fn complex_brancher(x: i32) -> i32 {\n    let mut acc = 0;\n",
    );
    for i in 0..24 {
        code.push_str(&format!("    if x == {i} {{ acc += {i}; }}\n"));
    }
    code.push_str("    acc\n}\n");
    // Function with high cognitive complexity (>15) but cyclomatic <= 20 (hits *value <= 20 branch)
    code.push_str(
        "pub fn nested_cog(a: bool, b: bool, c: bool, d: bool, e: bool) -> i32 {\n\
         if a { if b { if c { if d { if e { return 1; } else { return 2; } } } } }\n\
         if b { if c { if d { if e { return 3; } } } }\n\
         0\n}\n",
    );
    std::fs::write(src.join("lib.rs"), code).expect("write lib.rs");
    std::fs::write(dir.join("README.txt"), "non-source file\n").expect("write readme");
}

#[test]
fn test_tdg_helpers_and_pure_contracts() {
    // percentile: empty + normal + clamped upper bound
    assert_eq!(percentile(&[], 0.95), 0.0);
    assert_eq!(percentile(&[1.0, 2.0, 3.0], 0.5), 2.0);
    assert_eq!(percentile(&[1.0, 2.0, 3.0], 5.0), 3.0);

    // determine_satd_severity: all 3 partitions
    assert_eq!(determine_satd_severity("HACK"), "high");
    assert_eq!(determine_satd_severity("XXX"), "high");
    assert_eq!(determine_satd_severity("FIXME"), "medium");
    assert_eq!(determine_satd_severity("REFACTOR"), "medium");
    assert_eq!(determine_satd_severity("TODO"), "low");

    // identify_primary_factor & estimate_refactoring_hours
    let comps = TDGComponents {
        complexity: 0.1,
        churn: 5.0,
        coupling: 0.1,
        domain_risk: 0.1,
        duplication: 0.1,
        dead_code: 0.0,
    };
    assert_eq!(identify_primary_factor(&comps), "Frequent Changes");
    assert!(estimate_refactoring_hours(2.0) > 2.0);

    // resolve_file_path: absolute & relative
    let base = Path::new("/tmp/proj");
    assert_eq!(
        resolve_file_path(base, PathBuf::from("/abs/a.rs")),
        PathBuf::from("/abs/a.rs")
    );
    assert_eq!(
        resolve_file_path(base, PathBuf::from("src/a.rs")),
        PathBuf::from("/tmp/proj/src/a.rs")
    );

    // should_include_score: critical_only, threshold, include
    let low = make_tdg_score(1.5, TDGSeverity::Normal);
    let warn = make_tdg_score(2.2, TDGSeverity::Warning);
    let crit = make_tdg_score(3.5, TDGSeverity::Critical);
    assert!(!should_include_score(&low, 0.0, true));
    assert!(!should_include_score(&low, 2.0, false));
    assert!(should_include_score(&crit, 2.0, true));

    // apply_results_filtering: sorting + truncation + zero cap
    let items = vec![
        (low, PathBuf::from("a.rs")),
        (crit, PathBuf::from("b.rs")),
        (warn, PathBuf::from("c.rs")),
    ];
    let truncated = apply_results_filtering(items.clone(), 2);
    assert_eq!(truncated.len(), 2);
    assert_eq!(truncated[0].1, PathBuf::from("b.rs"));
    let all = apply_results_filtering(items, 0);
    assert_eq!(all.len(), 3);

    // create_summary_from_file_results: populated & empty
    let summary = create_summary_from_file_results(&all);
    assert_eq!(summary.total_files, 3);
    assert_eq!(summary.critical_files, 1);
    assert_eq!(summary.warning_files, 1);
    let empty_summary = create_summary_from_file_results(&[]);
    assert_eq!(empty_summary.average_tdg, 0.0);
}

#[tokio::test]
async fn test_comprehensive_analysis_satd_complexity_and_bail_flags() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_demo_rust_project(dir.path());
    // Non-UTF8 .rs file so process_file_for_satd exercises read_to_string Err branch
    std::fs::write(dir.path().join("src/non_utf8.rs"), [0xFF_u8, 0xFE, 0x00])
        .expect("write non_utf8");
    let out_file = dir.path().join("report.md");

    // 1. SATD + complexity + file output + include pattern
    handle_analyze_comprehensive(
        dir.path().to_path_buf(),
        ComprehensiveOutputFormat::Markdown,
        false,
        false,
        false,
        true,
        false,
        0.7,
        5,
        Some("*.rs".into()),
        None,
        Some(out_file.clone()),
        false,
        true,
        10,
    )
    .await
    .expect("comprehensive with complexity");
    assert!(out_file.exists());

    // 2. Empty dir (average_complexity == 0.0) + stdout output + include=None
    let empty_dir = tempfile::tempdir().expect("empty");
    handle_analyze_comprehensive(
        empty_dir.path().to_path_buf(),
        ComprehensiveOutputFormat::Json,
        false,
        false,
        false,
        true,
        false,
        0.7,
        5,
        None,
        None,
        None,
        false,
        false,
        5,
    )
    .await
    .expect("empty comprehensive");

    // 3. Unwired D75 flags each return honest errors
    for (dup, dead, def, tdg) in [
        (false, false, false, true),
        (false, true, false, false),
        (false, false, true, false),
        (true, false, false, false),
    ] {
        let res = handle_analyze_comprehensive(
            empty_dir.path().to_path_buf(),
            ComprehensiveOutputFormat::Summary,
            dup,
            dead,
            def,
            false,
            tdg,
            0.7,
            5,
            None,
            None,
            None,
            false,
            false,
            5,
        )
        .await;
        assert!(res.is_err());
    }
}

#[tokio::test]
async fn test_tdg_handler_watch_and_single_file_modes() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_demo_rust_project(dir.path());
    let lib_rs = dir.path().join("src/lib.rs");
    let out_file = dir.path().join("tdg.json");

    // 1. Watch mode without watch feature -> Err
    assert!(handle_analyze_tdg(
        dir.path().to_path_buf(),
        None,
        vec![],
        0.0,
        5,
        TdgOutputFormat::Json,
        false,
        None,
        false,
        false,
        vec![],
        true,
    )
    .await
    .is_err());

    // 2. Single file mode: relative, absolute, missing, critical_only skip, threshold skip, output file
    handle_analyze_tdg(
        dir.path().to_path_buf(),
        Some(PathBuf::from("src/lib.rs")),
        vec![],
        0.0,
        5,
        TdgOutputFormat::Json,
        true,
        Some(out_file.clone()),
        false,
        true,
        vec![],
        false,
    )
    .await
    .expect("single relative");
    assert!(out_file.exists());

    handle_analyze_tdg(
        dir.path().to_path_buf(),
        Some(lib_rs.clone()),
        vec![],
        99.0,
        5,
        TdgOutputFormat::Table,
        false,
        None,
        false,
        false,
        vec![],
        false,
    )
    .await
    .expect("single below threshold");

    handle_analyze_tdg(
        dir.path().to_path_buf(),
        Some(lib_rs),
        vec![],
        0.0,
        5,
        TdgOutputFormat::Table,
        false,
        None,
        true,
        false,
        vec![],
        false,
    )
    .await
    .expect("single critical_only");

    assert!(handle_analyze_tdg(
        dir.path().to_path_buf(),
        Some(PathBuf::from("nonexistent.rs")),
        vec![],
        0.0,
        5,
        TdgOutputFormat::Json,
        false,
        None,
        false,
        false,
        vec![],
        false,
    )
    .await
    .is_err());
}

#[tokio::test]
async fn test_tdg_handler_multi_file_and_project_modes() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_demo_rust_project(dir.path());

    // 1. Multiple files mode: real file, missing file, directory (calculate_file Err), high threshold filter
    handle_analyze_tdg(
        dir.path().to_path_buf(),
        None,
        vec![
            PathBuf::from("src/lib.rs"),
            PathBuf::from("missing.rs"),
            dir.path().join("src"),
        ],
        0.0,
        1,
        TdgOutputFormat::Json,
        false,
        None,
        false,
        false,
        vec![],
        false,
    )
    .await
    .expect("multi files");

    handle_analyze_tdg(
        dir.path().to_path_buf(),
        None,
        vec![PathBuf::from("src/lib.rs")],
        99.0,
        5,
        TdgOutputFormat::Json,
        false,
        None,
        false,
        false,
        vec![],
        false,
    )
    .await
    .expect("multi files filtered out");

    // 2. Project mode: normal (top=0) and critical_only (top=1)
    handle_analyze_tdg(
        dir.path().to_path_buf(),
        None,
        vec![],
        0.0,
        0,
        TdgOutputFormat::Json,
        false,
        None,
        false,
        false,
        vec![],
        false,
    )
    .await
    .expect("project normal");

    handle_analyze_tdg(
        dir.path().to_path_buf(),
        None,
        vec![],
        0.0,
        1,
        TdgOutputFormat::Table,
        false,
        None,
        true,
        false,
        vec![],
        false,
    )
    .await
    .expect("project critical_only");
}
