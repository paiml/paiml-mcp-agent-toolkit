use super::read::hash;
use super::tokens::grammar;
use super::*;

const SUM: &str = r#"
pub fn weigh(items: &[i64], limit: i64) -> i64 {
    let mut total = 0;
    for item in items.iter() {
        if *item > limit {
            total += *item * 2;
        } else {
            total -= *item;
        }
    }
    println!("result {}", total);
    total
}
"#;

fn run(files: &[(&str, &str)]) -> Report {
    let files: Vec<_> = files
        .iter()
        .map(|(f, s)| ((*f).to_string(), (*s).to_string()))
        .collect();
    find(&files, &Options::default())
}

/// The groups as `kind: file:line-end, ...`.
fn shown(report: &Report) -> Vec<String> {
    let place = |&i: &usize| {
        let f = &report.functions[i];
        format!("{}:{}-{}", f.file, f.line, f.end_line)
    };
    let group = |g: &Group| {
        let places: Vec<String> = g.members.iter().map(place).collect();
        format!("{:?}: {}", g.kind, places.join(", "))
    };
    report.groups.iter().map(group).collect()
}

#[test]
fn a_copied_function_is_one_group_with_its_whole_range() {
    let report = run(&[("src/a.rs", SUM), ("src/b.rs", SUM)]);
    assert_eq!(shown(&report), ["Exact: src/a.rs:2-13, src/b.rs:2-13"]);
    assert_eq!(report.spare_lines(&report.groups[0]), 12);
}

#[test]
fn comments_layout_and_visibility_make_no_difference() {
    let other = SUM
        .replace("pub fn", "pub(crate) fn")
        .replace("let mut total", "// the sum\n    let mut total")
        .replace(
            "total -= *item;",
            "total\n                -= *item; /* less */",
        );
    let report = run(&[("src/a.rs", SUM), ("src/b.rs", &other)]);
    assert_eq!(shown(&report), ["Exact: src/a.rs:2-13, src/b.rs:2-15"]);
}

#[test]
fn other_names_and_values_are_a_renamed_copy() {
    let other = SUM
        .replace("weigh", "measure")
        .replace("total", "sum")
        .replace("item", "entry")
        .replace("* 2", "* 7")
        .replace("result", "answer");
    let report = run(&[("src/a.rs", SUM), ("src/b.rs", &other)]);
    assert_eq!(shown(&report), ["Renamed: src/a.rs:2-13, src/b.rs:2-13"]);
}

#[test]
fn a_change_of_meaning_is_no_duplicate() {
    let changes = [
        ("a type", "limit: i64", "limit: i32"),
        ("an operator", "*item > limit", "*item < limit"),
        ("a called function", "items.iter()", "items.chunks()"),
        ("a macro", "println!", "eprintln!"),
        ("two names swapped", "total -= *item", "total -= limit"),
        ("a constant", "*item * 2", "*item * TWO"),
        (
            "the sort of a value",
            "println!(\"result {}\"",
            "println!(7",
        ),
        (
            "a passed function",
            "items.iter()",
            "items.iter().map(parse_a)",
        ),
    ];
    for (what, old, new) in changes {
        let other = SUM.replace(old, new);
        assert_ne!(other, SUM, "{what}");
        let report = run(&[("src/a.rs", SUM), ("src/b.rs", &other)]);
        let duplicates = report
            .groups
            .iter()
            .filter(|g| g.kind != Kind::Similar)
            .count();
        assert_eq!(duplicates, 0, "{what}: {:?}", shown(&report));
    }
}

#[test]
fn a_copy_with_added_lines_is_similar() {
    let other = SUM
        .replace(
            "let mut total = 0;",
            "let mut total = 0;\n    let started = now();",
        )
        .replace("    total\n}", "    log(started);\n    total\n}");
    let report = run(&[("src/a.rs", SUM), ("src/b.rs", &other)]);
    assert_eq!(shown(&report), ["Similar: src/a.rs:2-13, src/b.rs:2-15"]);
    assert!((0.8..1.0).contains(&report.groups[0].similarity));
}

#[test]
fn short_functions_and_different_functions_are_not_reported() {
    let short = "fn a(x: u8) -> u8 {\n    let y = x;\n    let z = y;\n    z\n}\n";
    let other = r#"
fn read(path: &str) -> Vec<String> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    lines.sort();
    lines.dedup();
    lines.retain(|line| !line.is_empty() && !line.starts_with('#'));
    lines
}
"#;
    let report = run(&[
        ("src/a.rs", short),
        ("src/b.rs", short),
        ("src/c.rs", other),
        ("src/d.rs", SUM),
    ]);
    assert_eq!(shown(&report), [""; 0]);
    assert_eq!(report.functions.len(), 2);
}

#[test]
fn tests_are_compared_with_tests_only() {
    let module = format!("#[cfg(test)]\nmod tests {{{SUM}}}\n");
    let marked = SUM.replace("pub fn", "#[test]\nfn");
    let files = [
        ("src/a.rs", SUM),
        ("src/b.rs", &module),
        ("src/c.rs", &marked),
        ("tests/d.rs", SUM),
    ];
    let report = run(&files);
    let test: Vec<_> = report
        .functions
        .iter()
        .map(|f| (f.file.as_str(), f.test))
        .collect();
    assert_eq!(
        test,
        [
            ("src/a.rs", false),
            ("src/b.rs", true),
            ("src/c.rs", true),
            ("tests/d.rs", true)
        ]
    );
    assert_eq!(
        shown(&report),
        ["Exact: src/b.rs:3-14, src/c.rs:3-14, tests/d.rs:2-13"]
    );
}

#[test]
fn the_inner_function_of_a_copied_function_is_not_counted_again() {
    let nested = format!("fn outer(items: &[i64]) -> i64 {{{SUM}    weigh(items, 3)\n}}\n");
    let report = run(&[("src/a.rs", &nested), ("src/b.rs", &nested)]);
    assert_eq!(shown(&report), ["Exact: src/a.rs:1-15, src/b.rs:1-15"]);
    let twice = nested.replace(
        "    weigh(items, 3)",
        &format!("    {{{SUM}}}\n    weigh(items, 3)"),
    );
    let report = run(&[("src/a.rs", &twice)]);
    assert_eq!(
        report.groups.len(),
        1,
        "two copies inside one function are a finding"
    );
}

#[test]
fn every_language_with_a_parser_finds_a_copy_and_a_renamed_copy() {
    let c = "int weigh(int *items, int count, int limit) {\n  int total = 0;\n  for (int i = 0; i < count; i++) {\n    if (items[i] > limit) {\n      total += items[i] * 2;\n    } else {\n      total -= items[i];\n    }\n  }\n  report(total);\n  return total;\n}\n";
    let script = "function weigh(items, limit) {\n  let total = 0;\n  for (const item of items) {\n    if (item > limit) {\n      total += item * 2;\n    } else {\n      total -= item;\n    }\n  }\n  report(\"result\", total);\n  return total;\n}\n";
    let python = "def weigh(items, limit):\n    total = 0\n    for item in items:\n        if item > limit:\n            total += item * 2\n        elif item == 0:\n            total += limit\n        else:\n            total -= item\n    report(\"result\", total, end=1)\n    print(total)\n    return total\n";
    let lua = "function weigh(items, limit)\n  local total = 0\n  for _, item in ipairs(items) do\n    if item > limit then\n      total = total + item * 2\n    else\n      total = total - item\n    end\n  end\n  print(\"result\", total)\n  return total\nend\n";
    let go = "package x\n\nfunc weigh(items []int, limit int) int {\n\ttotal := 0\n\tfor _, item := range items {\n\t\tif item > limit {\n\t\t\ttotal += item * 2\n\t\t} else {\n\t\t\ttotal -= item\n\t\t}\n\t}\n\treport(\"result\", total)\n\treturn total\n}\n";
    let all = [
        ("c", c),
        ("cpp", c),
        ("h", c),
        ("js", script),
        ("ts", script),
        ("tsx", script),
        ("py", python),
        ("lua", lua),
        ("go", go),
    ];
    for (ending, source) in all {
        if grammar(ending).is_none() {
            assert_eq!(ending, "go", "the default build reads {ending}");
            continue;
        }
        let renamed = source
            .replace("weigh", "measure")
            .replace("total", "sum")
            .replace("* 2", "* 9");
        let other = source
            .replace("report(", "send(")
            .replace("print(", "write(");
        let (a, b, c, d) = (
            format!("a.{ending}"),
            format!("b.{ending}"),
            format!("c.{ending}"),
            format!("d.{ending}"),
        );
        let report = run(&[(&a, source), (&b, source), (&c, &renamed), (&d, &other)]);
        assert_eq!(
            report.not_measured.len(),
            0,
            "{ending}: {:?}",
            report.not_measured
        );
        let names: Vec<_> = report.functions.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["weigh", "weigh", "measure", "weigh"], "{ending}");
        let duplicates: Vec<_> = report
            .groups
            .iter()
            .filter(|g| g.kind != Kind::Similar)
            .collect();
        assert_eq!(duplicates.len(), 1, "{ending}: {:?}", shown(&report));
        assert_eq!(
            (duplicates[0].kind, &duplicates[0].members[..]),
            (Kind::Renamed, &[0, 1, 2][..]),
            "{ending}"
        );
    }
}

#[test]
fn an_arrow_function_has_the_name_it_is_assigned_to() {
    let source = "const weigh = (items, limit) => {\n  let total = 0;\n  for (const item of items) {\n    if (item > limit) {\n      total += item * 2;\n    } else {\n      total -= item;\n    }\n  }\n  report(\"result\", total);\n  return total;\n};\n";
    assert_eq!(run(&[("a.js", source)]).functions[0].name, "weigh");
}

#[test]
fn what_cannot_be_read_is_not_measured() {
    let broken = format!("{SUM}\nfn half(x: u8 {{\n");
    let report = run(&[("a.kt", "fun a() {}"), ("b.rs", &broken), ("c.rs", SUM)]);
    let why: Vec<_> = report
        .not_measured
        .iter()
        .map(|(f, w)| (f.as_str(), *w))
        .collect();
    let no_parser = "no parser for this language in this build";
    assert_eq!(
        why,
        [("a.kt", no_parser), ("b.rs", "does not parse completely")]
    );
    assert_eq!(
        shown(&report),
        ["Exact: b.rs:2-13, c.rs:2-13"],
        "the whole functions still count"
    );
}

#[test]
fn the_result_does_not_depend_on_the_order_of_the_files() {
    let gapped = SUM.replace(
        "let mut total = 0;",
        "let mut total = 0;\n    let started = now();",
    );
    let mut files = [
        ("a.rs", SUM),
        ("b.rs", &gapped),
        ("c.rs", SUM),
        ("d.rs", &gapped),
    ];
    let first = shown(&run(&files));
    files.reverse();
    assert_eq!(shown(&run(&files)), first);
    assert_eq!(first.len(), 3, "{first:?}");
}

/// Baselines store the number. If this test fails, every baseline is void.
#[test]
fn the_fingerprint_is_the_same_in_every_version() {
    let report = run(&[("a.rs", SUM)]);
    assert_eq!(hash(["a", "b"]), 12_340_099_932_563_210_358);
    assert_eq!(report.functions[0].renamed, 13_583_383_212_789_298_012);
}

#[test]
fn functions_that_pass_on_other_functions_are_no_copies() {
    let passes = SUM.replace("items.iter()", "items.iter().map(parse_a)");
    let other = passes.replace("parse_a", "parse_b");
    let report = run(&[("a.rs", &passes), ("b.rs", &other)]);
    assert_eq!(shown(&report), ["Similar: a.rs:2-13, b.rs:2-13"]);
}
