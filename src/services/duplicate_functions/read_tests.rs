use super::*;

const LONG: &str = "fn f(items: &[u32]) -> u32 {\n    let mut sum = 0;\n    for item in items {\n        sum += item * 2 + sum % 7;\n        sum -= item / 3 + sum % 5;\n        sum += item * 4 + sum % 3;\n    }\n    sum\n}\n";

fn functions(file: &str, source: &str) -> Vec<Function> {
    read_file(file, source, &Options::default()).0
}

#[test]
fn only_functions_of_a_certain_size_are_read() {
    let source = format!("{LONG}fn g() {{\n\n\n\n\n}}\n");
    let found = functions("a.rs", &source);
    let places: Vec<_> = found
        .iter()
        .map(|f| (f.name.as_str(), f.line, f.end_line, f.lines()))
        .collect();
    assert_eq!(places, [("f", 1, 9, 9)]);
    assert!(
        functions("a.rs", &LONG.replace('\n', " ")).is_empty(),
        "one line"
    );
}

#[test]
fn the_numbers_tell_exact_from_renamed() {
    let [a, b, c] = [
        LONG.to_string(),
        LONG.replace("sum", "all"),
        LONG.replace("* 2", "/ 2"),
    ]
    .map(|source| functions("a.rs", &source).remove(0));
    assert_ne!(a.exact, b.exact);
    assert_eq!(a.renamed, b.renamed);
    assert_ne!(a.renamed, c.renamed);
}

#[test]
fn test_code_is_known_by_its_attribute_or_its_path() {
    for (test, before) in [
        (false, ""),
        (false, "#[inline]\n"),
        (false, "#[cfg(not(test))]\n"),
        (true, "#[test]\n"),
        (true, "#[test]\n// why\n#[ignore]\n"),
        (true, "#[tokio::test(flavor = \"multi_thread\")]\n"),
        (true, "#[cfg(all(test, unix))]\n"),
    ] {
        let found = functions("src/a.rs", &format!("{before}{LONG}"));
        assert_eq!(found[0].test, test, "{before}");
    }
    let paths = [
        "tests/a.rs",
        "src/a_tests.rs",
        "src/tests/a.rs",
        "a.test.ts",
        "test_a.py",
        "spec/a.js",
    ];
    assert!(paths.into_iter().all(is_test_path));
    assert!(!["src/attest.rs", "src/latest/a.rs", "src/contest.py"]
        .into_iter()
        .any(is_test_path));
}

#[test]
fn a_nested_function_knows_the_one_around_it() {
    let source = format!("fn outer() -> u32 {{\n{LONG}    f(&[1, 2, 3])\n}}\n");
    let found = functions("a.rs", &source);
    let inner = found.iter().find(|f| f.name == "f").expect("the inner one");
    let outer = found
        .iter()
        .find(|f| f.name == "outer")
        .expect("the outer one");
    assert_eq!((inner.outer, outer.outer), (Some((1, 12)), None));
    assert!(inner.is_inside(outer) && !outer.is_inside(inner));
}

#[test]
fn a_file_without_a_complete_verdict_says_why() {
    let note = |file: &str, source: &str| read_file(file, source, &Options::default()).1;
    assert_eq!(note("a.rs", LONG), None);
    assert_eq!(
        note("a.kt", LONG),
        Some("no parser for this language in this build")
    );
    assert_eq!(
        note("a.rs", "fn half(x {"),
        Some("does not parse completely")
    );
}

#[test]
fn a_renamed_copy_has_the_same_runs_of_symbols() {
    let copy = LONG.replace("sum", "all").replace("% 7", "% 9");
    let (a, b) = (functions("a.rs", LONG), functions("a.rs", &copy));
    assert_ne!(a[0].exact, b[0].exact);
    assert_eq!(a[0].renamed, b[0].renamed);
    assert_eq!(a[0].shingles, b[0].shingles);
    assert!(
        a[0].shingles.windows(2).all(|w| w[0] < w[1]),
        "sorted, each once"
    );
}
