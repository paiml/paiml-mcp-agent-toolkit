use super::*;
use crate::cli::DuplicateOutputFormat as Format;
use serde_json::Value;

/// Thirteen lines, and more than the 50 tokens that a comparison needs.
const TALLY: &str = "\
pub fn tally(values: &[i64], limit: i64) -> i64 {
    let mut total = 0i64;
    let mut seen = 0usize;
    for value in values {
        if *value > limit {
            total = total.wrapping_add(value * 3);
            seen += 1;
        } else {
            total = total.wrapping_sub(value / 2);
        }
    }
    total + seen as i64
}
";

fn renamed() -> String {
    TALLY
        .replace("tally", "count")
        .replace("total", "sum")
        .replace("* 3", "* 4")
}

fn near_miss() -> String {
    TALLY.replace(
        "    total + seen",
        "    if seen > 100 {\n        total = 0;\n    }\n    total + seen",
    )
}

fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("a folder");
    for (name, source) in files {
        std::fs::write(folder.path().join(name), source).expect("write");
    }
    folder
}

fn config(folder: &tempfile::TempDir, kind: DuplicateType) -> DuplicateAnalysisConfig {
    DuplicateAnalysisConfig {
        project_path: folder.path().to_path_buf(),
        detection_type: kind,
        threshold: 0.8,
        min_lines: 5,
        max_tokens: None,
        format: Format::Json,
        perf: false,
        include: None,
        exclude: None,
        output: None,
        top_files: 0,
    }
}

fn report(files: &[(&str, &str)], kind: DuplicateType) -> DuplicateReport {
    measure(&config(&project(files), kind))
}

fn json(report: &DuplicateReport, top_files: usize) -> Value {
    let text = output::render(report, &Format::Json, top_files).expect("a report");
    serde_json::from_str(&text).expect("JSON")
}

fn text(report: &DuplicateReport, format: Format, top_files: usize) -> String {
    output::render(report, &format, top_files).expect("a report")
}

/// `n` pairs of copies. Pair `i` has its own constant, and `i` more lines than pair 0.
fn pairs(n: usize) -> DuplicateReport {
    let files: Vec<(String, String)> = (0..n)
        .flat_map(|i| {
            let extra = format!("    seen += LIMIT_{i};\n").repeat(i + 1);
            let source = TALLY.replace("    total + seen", &format!("{extra}    total + seen"));
            [
                (format!("a{i:02}.rs"), source.clone()),
                (format!("b{i:02}.rs"), source),
            ]
        })
        .collect();
    let files: Vec<(&str, &str)> = files.iter().map(|(f, s)| (&**f, &**s)).collect();
    report(&files, DuplicateType::Renamed)
}

#[test]
fn every_detection_type_lists_what_its_name_says() {
    let (renamed, near) = (renamed(), near_miss());
    let files = [
        ("a.rs", TALLY),
        ("b.rs", TALLY),
        ("c.rs", &renamed),
        ("d.rs", &near),
    ];
    let cases = [
        (DuplicateType::Exact, [1, 0, 0], 26),
        (DuplicateType::Renamed, [0, 1, 0], 39),
        (DuplicateType::Gapped, [0, 1, 1], 39),
        (DuplicateType::Fuzzy, [0, 1, 1], 39),
        (DuplicateType::All, [0, 1, 1], 39),
        (DuplicateType::Semantic, [0, 0, 0], 0),
    ];
    for (kind, [exact, renamed, similar], lines) in cases {
        let found = json(&report(&files, kind.clone()), 0);
        assert_eq!(found["exact_duplicates"], exact, "{kind}");
        assert_eq!(found["renamed_duplicates"], renamed, "{kind}");
        assert_eq!(found["structural_similarities"], similar, "{kind}");
        assert_eq!(found["total_duplicates"], exact + renamed, "{kind}");
        assert_eq!(
            found["duplicate_lines"], lines,
            "similar lines do not count: {kind}"
        );
        assert_eq!(found["total_lines"], 13 * 3 + 16, "{kind}");
    }
}

#[test]
fn a_block_says_where_its_functions_are_and_what_they_share() {
    let renamed = renamed();
    let found = json(
        &report(&[("a.rs", TALLY), ("b.rs", &renamed)], DuplicateType::All),
        0,
    );
    let block = &found["duplicate_blocks"][0];
    assert_eq!(block["clone_type"], "renamed");
    assert_eq!(
        (&block["lines"], &block["similarity"]),
        (&13.into(), &1.0.into())
    );
    assert_eq!(block["in_tests"], false);
    assert!(block["tokens"].as_u64() > Some(50));
    let place = &block["locations"][1];
    assert_eq!(
        (&place["start_line"], &place["end_line"]),
        (&1.into(), &13.into())
    );
    assert_eq!(place["name"], "count");
    let first_line = "pub fn count(values: &[i64], limit: i64) -> i64 {";
    assert_eq!(place["content_preview"], first_line);
    let hash = block["hash"].as_str().expect("a text").to_string();
    let moved = format!("\n\n{renamed}").replace("seen", "met");
    let again = json(
        &report(&[("x.rs", TALLY), ("y.rs", &moved)], DuplicateType::All),
        0,
    );
    assert_eq!(
        again["duplicate_blocks"][0]["hash"],
        hash.as_str(),
        "the content names it"
    );
}

#[test]
fn the_similarity_of_a_near_miss_is_measured_and_the_threshold_selects() {
    let near = near_miss();
    let folder = project(&[("a.rs", TALLY), ("b.rs", &near)]);
    let at = |threshold: f64| {
        let config = DuplicateAnalysisConfig {
            threshold,
            ..config(&folder, DuplicateType::All)
        };
        measure(&config)
            .similar_blocks
            .first()
            .map(|b| b.similarity)
    };
    let similarity = at(0.5).expect("a near miss");
    assert!((0.6..1.0).contains(&similarity), "{similarity}");
    assert_eq!(at(similarity - 0.01), Some(similarity));
    assert_eq!(at(similarity + 0.01), None);
}

#[test]
fn unrelated_files_and_an_empty_folder_have_no_duplicates() {
    let other = "// one\n// two\n// three\n// four\n// five\nstruct Beta {\n    size: u64,\n}\n";
    let found = report(&[("a.rs", TALLY), ("b.rs", other)], DuplicateType::All);
    assert_eq!(
        (found.duplicate_blocks.len(), found.duplicate_lines),
        (0, 0)
    );
    assert_eq!(found.duplication_percentage, 0.0);
    let empty = report(&[], DuplicateType::All);
    assert_eq!((empty.total_lines, empty.duplication_percentage), (0, 0.0));
}

#[test]
fn a_file_is_never_more_than_wholly_duplicated() {
    // `inner` is copied together with `outer`, and once more alone: its lines count once.
    let outer = format!("fn outer(x: &[i64]) -> i64 {{\n{TALLY}    tally(x, 3)\n}}\n");
    let files = [("a.rs", &*outer), ("b.rs", &*outer), ("c.rs", TALLY)];
    let found = report(&files, DuplicateType::All);
    for (file, stats) in &found.file_statistics {
        assert_eq!(stats.duplicate_lines, stats.total_lines, "{file}");
        assert_eq!(stats.duplication_percentage, 100.0, "{file}");
    }
    assert_eq!((found.duplicate_lines, found.total_lines), (45, 45));
}

#[test]
fn a_language_without_a_parser_is_not_measured_and_not_zero() {
    let java = "class A { int f() { return 1; } }\n";
    let found = json(
        &report(&[("a.rs", TALLY), ("A.java", java)], DuplicateType::All),
        0,
    );
    let why = "no parser for this language in this build";
    let files = found["not_measured"][why].as_array().expect("a list");
    assert!(files[0].as_str().expect("a file").ends_with("A.java"));
    assert_eq!(found["total_lines"], 13, "only the measured file");
    assert_eq!(found["metrics"]["files_processed"], 1);
    let summary = text(
        &report(&[("A.java", java)], DuplicateType::All),
        Format::Summary,
        0,
    );
    assert!(summary.contains("Not measured: 1 file(s)"), "{summary}");
}

#[tokio::test]
async fn a_project_without_a_measured_file_is_refused() {
    let folder = project(&[("A.java", "class A {}\n")]);
    let config = config(&folder, DuplicateType::All);
    let error = handle_analyze_duplicates(config)
        .await
        .expect_err("0 of 0 lines");
    assert!(error.to_string().contains("not a clean result"), "{error}");
}

#[test]
fn the_options_leave_out_short_and_long_functions() {
    let folder = project(&[("a.rs", TALLY), ("b.rs", TALLY)]);
    let blocks = |min_lines: usize, max_tokens: Option<usize>| {
        let base = config(&folder, DuplicateType::All);
        let config = DuplicateAnalysisConfig {
            min_lines,
            max_tokens,
            ..base
        };
        measure(&config).duplicate_blocks.len()
    };
    let found = [
        blocks(13, None),
        blocks(14, None),
        blocks(5, Some(60)),
        blocks(5, Some(500)),
    ];
    assert_eq!(found, [1, 0, 0, 1]);
}

#[test]
fn a_filter_is_a_glob_or_a_part_of_the_path() {
    let path = Path::new("/home/u/project/src/utils/path_validator.rs");
    for pattern in [
        "**/*.rs",
        "*.rs",
        "**",
        "**/utils/*.rs",
        "path_validator",
        ".rs",
    ] {
        assert!(is_selected(path, Some(pattern), None), "{pattern}");
        assert!(!is_selected(path, None, Some(pattern)), "{pattern}");
    }
    for pattern in ["**/*.py", "tests", "[broken"] {
        assert!(!is_selected(path, Some(pattern), None), "{pattern}");
        assert!(is_selected(path, None, Some(pattern)), "{pattern}");
    }
}

#[test]
fn the_three_text_formats_list_none_twenty_and_all_groups() {
    let report = pairs(25);
    let groups = |format| {
        let text = text(&report, format, 3);
        assert!(!text.contains('\u{1b}'), "no colour in a file");
        assert_eq!(text.matches(" duplication (").count(), 3, "{text}");
        assert!(text.contains("Copied functions: 25 group(s)"), "{text}");
        (
            text.matches(" copies of a function, ").count(),
            text.contains("... and 5 more"),
        )
    };
    assert_eq!(groups(Format::Summary), (0, false));
    assert_eq!(groups(Format::Human), (20, true));
    assert_eq!(groups(Format::Detailed), (25, false));
}

#[test]
fn top_files_limits_the_lists_and_no_number() {
    let report = pairs(6);
    let all = json(&report, 0);
    assert_eq!(all["duplicate_blocks"].as_array().map(Vec::len), Some(6));
    assert_eq!(all["listing"]["files_truncated"], false);
    for limit in [1, 3, 5, 12, 100] {
        let some = json(&report, limit);
        for key in [
            "total_duplicates",
            "duplicate_lines",
            "total_lines",
            "duplication_percentage",
            "exact_duplicates",
            "metrics",
        ] {
            assert_eq!(some[key], all[key], "{key} at {limit}");
        }
        let listing = &some["listing"];
        assert_eq!(listing["files_listed"], limit.min(12));
        assert_eq!(listing["files_total"], 12);
        assert_eq!(listing["files_truncated"], limit < 12);
        let listed = some["duplicate_blocks"].as_array().map(Vec::len);
        assert_eq!(
            listing["blocks_listed"].as_u64().map(|n| n as usize),
            listed
        );
        assert_eq!(listing["blocks_truncated"], listed < Some(6));
    }
    let rows = |limit| text(&report, Format::Csv, limit).lines().count() - 1;
    assert_eq!((rows(0), rows(2)), (6, 2));
}

#[test]
fn csv_names_every_function_and_the_kind_of_copy() {
    let (renamed, near) = (renamed(), near_miss());
    let files = [
        ("a.rs", TALLY),
        ("b.rs", &*renamed),
        ("c.rs", TALLY),
        ("d.rs", &*near),
    ];
    let csv = text(&report(&files, DuplicateType::All), Format::Csv, 0);
    let mut rows = csv.lines();
    assert_eq!(
        rows.next(),
        Some("Type,File1,Start1,End1,File2,Start2,End2")
    );
    let rows: Vec<Vec<&str>> = rows.map(|row| row.split(',').collect()).collect();
    assert!(rows.iter().all(|row| row.len() == 7), "{csv}");
    let kinds: Vec<&str> = rows.iter().map(|row| row[0]).collect();
    assert_eq!(
        kinds,
        ["renamed", "renamed", "near-miss", "near-miss", "near-miss"]
    );
    for (file, _) in files {
        assert!(csv.contains(&format!("{file},1,1")), "{file}: {csv}");
    }
}

#[test]
fn sarif_tells_a_copy_from_a_hint_and_names_this_pmat() {
    let near = near_miss();
    let files = [("a.rs", TALLY), ("b.rs", TALLY), ("d.rs", &near)];
    let sarif = text(&report(&files, DuplicateType::All), Format::Sarif, 0);
    let sarif: Value = serde_json::from_str(&sarif).expect("JSON");
    let run = &sarif["runs"][0];
    assert_eq!(run["tool"]["driver"]["version"], env!("CARGO_PKG_VERSION"));
    let results = run["results"].as_array().expect("a list");
    let rules: Vec<_> = results
        .iter()
        .map(|r| (&r["ruleId"], &r["level"]))
        .collect();
    let expected = [
        ("duplicate-code".into(), "warning".into()),
        ("similar-code".into(), "note".into()),
    ];
    let expected: Vec<(&Value, &Value)> = expected.iter().map(|(a, b)| (a, b)).collect();
    assert_eq!(rules, expected);
}

#[test]
fn files_with_the_same_name_are_told_apart() {
    let folder = tempfile::tempdir().expect("a folder");
    for part in ["one", "two"] {
        std::fs::create_dir(folder.path().join(part)).expect("a folder");
        std::fs::write(folder.path().join(part).join("same.rs"), TALLY).expect("write");
    }
    let report = measure(&config(&folder, DuplicateType::All));
    let summary = text(&report, Format::Summary, 0);
    assert!(
        summary.contains("one/same.rs") && summary.contains("two/same.rs"),
        "{summary}"
    );
}

/// Falsifies `detection_mode_superset` in `contracts/pmat-no-fabrication-v1.yaml`.
#[test]
fn the_default_type_finds_what_every_other_type_finds() {
    let (renamed, near_miss) = (renamed(), near_miss());
    let files = [
        ("a.rs", TALLY),
        ("b.rs", TALLY),
        ("c.rs", &*renamed),
        ("d.rs", &*near_miss),
    ];
    let places = |kind| {
        let report = report(&files, kind);
        let blocks = report.duplicate_blocks.iter().chain(&report.similar_blocks);
        let places = blocks.flat_map(|block| &block.locations);
        let name = |place: &DuplicateLocation| {
            let file = Path::new(&place.file).file_name().expect("a file name");
            file.to_string_lossy().into_owned()
        };
        places.map(name).collect::<BTreeSet<_>>()
    };
    let all = places(DuplicateType::All);
    assert_eq!(places(DuplicateType::Exact).len(), 2);
    for kind in [
        DuplicateType::Exact,
        DuplicateType::Renamed,
        DuplicateType::Gapped,
        DuplicateType::Fuzzy,
    ] {
        assert!(places(kind.clone()).is_subset(&all), "{kind}");
    }
}

#[test]
fn a_file_that_is_not_utf_8_is_measured() {
    let folder = project(&[("a.rs", TALLY)]);
    let latin_1 = [b"// \xe9t\xe9\n", TALLY.as_bytes()].concat();
    std::fs::write(folder.path().join("b.rs"), latin_1).expect("write");
    let report = measure(&config(&folder, DuplicateType::All));
    assert_eq!(report.file_statistics.len(), 2);
    assert_eq!(report.duplicate_blocks.len(), 1);
}
