use super::super::{create_analyzer, Language};

/// (cyclomatic, cognitive, nesting) of each function.
fn scores(language: Language, text: &str) -> Vec<(String, u16, u16, u8)> {
    let analyzer = create_analyzer(language);
    let functions = analyzer.extract_functions(text);
    let scores = analyzer.score(text, &functions);
    let row = |(f, m): (super::FunctionInfo, super::ComplexityMetrics)| {
        (f.name, m.cyclomatic, m.cognitive, m.nesting_max)
    };
    functions.into_iter().zip(scores).map(row).collect()
}

fn only(language: Language, text: &str) -> (u16, u16) {
    let all = scores(language, text);
    assert_eq!(all.len(), 1, "one function in {text}: {all:?}");
    (all[0].1, all[0].2)
}

/// GH-2825, with the numbers of ESLint and SonarJS from the report.
#[test]
fn typescript_as_eslint_and_sonarjs_count_it() {
    let text = "export function ops(a: number, b?: number) {\n  if (a && b || a > 1) {\n    return b ?? 1;\n  }\n  return a ? 1 : 2;\n}\n\nexport function tight(a: number) {\n  if(a) {\n    return 1;\n  }\n  return 2;\n}\n\nexport function flat(a: number) {\n  let r = 0;\n  if (a > 1) {\n    r += 1;\n  }\n  if (a > 2) {\n    r += 1;\n  }\n  return r;\n}\n";
    let expected = [("ops", 6, 3, 1), ("tight", 2, 1, 1), ("flat", 3, 2, 1)];
    let expected = expected.map(|(name, a, b, c)| (name.to_string(), a, b, c));
    assert_eq!(scores(Language::TypeScript, text), expected);
}

#[test]
fn javascript_constructs() {
    let cases = [
        ("if (a) { b(); } else if (c) { d(); } else { e(); }", (3, 3)),
        (
            "switch (a) { case 1: b(); break; case 2: c(); break; default: d(); }",
            (2, 1),
        ),
        ("try { b(); } catch (e) { if (e) { c(); } }", (3, 3)),
        ("for (const x of a) { if (x) { continue; } }", (3, 3)),
        (
            "return a.map((x) => { if (x) { return 1; } return 2; });",
            (2, 2),
        ),
        ("return (a && b) && c;", (3, 1)),
        ("return a && b || c && d;", (4, 2)),
        (
            "a ||= 1; return \"if (a && b) for (;;)\"; // if (a)",
            (2, 0),
        ),
        ("return a ? (b ? 1 : 2) : 3;", (3, 3)),
        ("while (a) { while (b) { a--; } }", (3, 3)),
    ];
    for (body, expected) in cases {
        let text = format!("function f(a, b, c, d) {{\n  {body}\n}}\n");
        for language in [Language::JavaScript, Language::TypeScript] {
            let (_, cyclomatic, cognitive, _) = scores(language, &text).remove(0);
            assert_eq!((cyclomatic, cognitive), expected, "{body}");
        }
    }
}

#[test]
fn javascript_lookup_vs_complex_switch() {
    let cases = [
        (
            "switch (a) { case 1: if (b) { c(); } break; case 2: d(); break; default: e(); }",
            (4, 3),
        ),
        (
            "switch (a) { case 1: b(); break; case 2: c(); break; default: if (d) { b(); } }",
            (4, 3),
        ),
        (
            "switch (a && b) { case 1: return 1; case 2: return 2; default: return 0; }",
            (3, 2),
        ),
        (
            "switch (a) { case 1: { b(); c(); } break; case 2: d(); break; default: e(); }",
            (3, 1),
        ),
    ];
    for (body, expected) in cases {
        let text = format!("function f(a, b, c, d, e) {{\n  {body}\n}}\n");
        for language in [Language::JavaScript, Language::TypeScript] {
            let (_, cyclomatic, cognitive, _) = scores(language, &text).remove(0);
            assert_eq!((cyclomatic, cognitive), expected, "{body}");
        }
    }
}

#[test]
fn a_cast_and_a_tag_are_both_read() {
    let cast = "function f(a: unknown) {\n  const b = <string>a;\n  if (b && a) {\n    return 1;\n  }\n}\n";
    let tag = "function F(a: number) {\n  if (a && 1) {\n    return <b>{a}</b>;\n  }\n}\n";
    assert_eq!(only(Language::TypeScript, cast), (3, 2));
    assert_eq!(only(Language::TypeScript, tag), (3, 2));
}

#[test]
fn python_constructs() {
    let cases = [
        (
            "if a:\n        b()\n    elif c:\n        d()\n    else:\n        e()",
            (3, 3),
        ),
        ("if a and b or c:\n        d()", (4, 3)),
        ("return [x for x in a if x]", (3, 0)),
        ("return a if b else c", (2, 1)),
        (
            "try:\n        b()\n    except E:\n        if c:\n            d()",
            (3, 3),
        ),
        ("for x in a:\n        if x:\n            b()", (3, 3)),
        (
            "match a:\n        case 1:\n            b()\n        case _:\n            c()",
            (2, 1),
        ),
        ("return 'if a and b'  # if a", (1, 0)),
    ];
    for (body, expected) in cases {
        let text = format!("def f(a, b, c):\n    {body}\n");
        assert_eq!(only(Language::Python, &text), expected, "{body}");
    }
}

#[test]
fn c_and_cpp_constructs() {
    let cases = [
        ("if (a) { b(); } else if (c) { d(); } else { e(); }", (3, 3)),
        ("switch (a) { case 1: b(); break; default: d(); }", (2, 1)),
        ("do { a--; } while (a && b);", (3, 2)),
        ("return a ? 1 : 2;", (2, 1)),
        ("if(a) goto end; end: return 1;", (2, 2)),
    ];
    for (body, expected) in cases {
        let text = format!("int f(int a, int b) {{\n  {body}\n}}\n");
        assert_eq!(only(Language::C, &text), expected, "{body}");
        assert_eq!(only(Language::CPP, &text), expected, "{body}");
    }
}

#[test]
fn go_constructs() {
    let cases = [
        ("if a { b() } else if c { d() } else { e() }", (3, 3)),
        ("for a { if a && b { c() } }", (4, 4)),
        ("switch a { case 1: b(); default: c() }", (2, 1)),
        (
            "switch a { case 1: return 10; case 2: return 20; case 3: return 30; default: return 0 }",
            (2, 1),
        ),
        (
            "switch a { case 1: if b { return 10 }; case 2: return 20; default: return 0 }",
            (4, 3),
        ),
        ("select { case <-a: b(); default: c() }", (2, 1)),
        ("g := func() { if a { b() } }; g()", (2, 2)),
    ];
    for (body, expected) in cases {
        let text = format!("package p\n\nfunc f(a, b, c int) {{\n  {body}\n}}\n");
        assert_eq!(only(Language::Go, &text), expected, "{body}");
    }
}

#[test]
fn lua_constructs() {
    let cases = [
        ("if a then b() elseif c then d() else e() end", (3, 3)),
        ("if a and b or c then d() end", (4, 3)),
        ("while a do if b then c() end end", (3, 3)),
        ("repeat a() until b", (2, 1)),
    ];
    for (body, expected) in cases {
        let text = format!("function f(a, b, c)\n  {body}\nend\n");
        assert_eq!(only(Language::Lua, &text), expected, "{body}");
    }
}

/// Languages without a grammar are read word by word. The common cases have to be right.
#[test]
fn languages_without_a_grammar() {
    let flat = "  if (a) {\n    b();\n  }\n  if(a) {\n    b();\n  }\n";
    let deep = "  while (a) {\n    if (a && b) {\n      c();\n    }\n  }\n";
    let chain = "  if (a) {\n    b();\n  } else if (c) {\n    d();\n  } else {\n    e();\n  }\n";
    let languages = [
        (Language::Java, "class A {\nint f(int a) {\nBODY}\n}\n"),
        (Language::CSharp, "class A {\nint F(int a)\n{\nBODY}\n}\n"),
        (Language::PHP, "function f($a) {\nBODY}\n"),
        (Language::Kotlin, "fun f(a: Int) {\nBODY}\n"),
        (Language::Swift, "func f(a: Int) {\nBODY}\n"),
    ];
    for (language, shell) in languages {
        for (body, expected) in [(flat, (3, 2)), (deep, (4, 4))] {
            let text = shell.replace("BODY", body);
            assert_eq!(only(language, &text), expected, "{language:?}: {text}");
        }
    }
    let text = languages[0].1.replace("BODY", chain);
    assert_eq!(only(Language::Java, &text), (3, 3));
}

#[test]
fn a_method_called_catch_is_no_branch() {
    let text = "class A {\nint f(int a) {\n  return p.catch(a).match(a); // if (a)\n}\n}\n";
    assert_eq!(only(Language::Java, text), (1, 0));
    let text = "class A {\nint f(int a) {\n  int match = 0;\n  if (match || a) {\n    match = 1;\n  }\n  return match;\n}\n}\n";
    assert_eq!(only(Language::Java, text), (3, 2));
}

/// The function that is asked for, not one that begins before it.
#[test]
fn a_function_inside_a_long_one() {
    let text = "function outer(a) {\n  if (a) { a(); }\n  function inner(b) {\n    return b;\n  }\n  if (a) { a(); }\n}\n";
    let analyzer = create_analyzer(Language::JavaScript);
    let info = super::FunctionInfo {
        name: "inner".to_string(),
        line_start: 2,
        line_end: 4,
    };
    assert_eq!(analyzer.estimate_complexity(text, &info).cyclomatic, 1);
}

/// Two functions on one line are told apart by their names.
#[test]
fn functions_on_one_line() {
    let text = "function f(a) { return a; } function g(a) { if (a) { return 1; } }\n";
    let analyzer = create_analyzer(Language::JavaScript);
    let info = |name: &str| super::FunctionInfo {
        name: name.to_string(),
        line_start: 0,
        line_end: 0,
    };
    let scores = analyzer.score(text, &[info("f"), info("g")]);
    let cyclomatic: Vec<_> = scores.iter().map(|m| m.cyclomatic).collect();
    assert_eq!(cyclomatic, [1, 2]);
}

/// A file with 20,000 operators in a row does not overflow the stack.
#[test]
fn a_long_expression() {
    let text = format!(
        "function f(a) {{\n  return a{};\n}}\n",
        " && a".repeat(20_000)
    );
    assert_eq!(only(Language::JavaScript, &text), (255, 1));
}

#[test]
fn switch_edge_cases_go_and_fallthrough() {
    // Go multi-type type_case lookup table -> +1 cyclomatic
    let go_type = "package p\nfunc kind(x any) string {\n  switch x.(type) {\n  case int, int64:\n    return \"int\"\n  case float32, float64:\n    return \"float\"\n  default:\n    return \"other\"\n  }\n}\n";
    assert_eq!(only(Language::Go, go_type), (2, 1));

    // Go tagless switch (if/else-if chain) -> NOT a lookup table (+3 arms = 4)
    let go_tagless = "package p\nfunc classify(a, b, c int) int {\n  switch {\n  case a > 0:\n    return 1\n  case b < 0:\n    return 2\n  case c == 42:\n    return 3\n  default:\n    return 0\n  }\n}\n";
    assert_eq!(only(Language::Go, go_tagless), (4, 1));

    // Go empty-arm select -> NOT a lookup table (+3 cases = 4)
    let go_select = "package p\nfunc wait(a, b, c chan struct{}) {\n  select {\n  case <-a:\n  case <-b:\n  case <-c:\n  default:\n  }\n}\n";
    assert_eq!(only(Language::Go, go_select), (4, 1));

    // Default-only switch -> 0 branches (cyclomatic 1)
    let default_only = "function f(x) { switch (x) { default: return 0; } }\n";
    assert_eq!(only(Language::JavaScript, default_only), (1, 1));

    // Non-empty fallthrough switch -> NOT a lookup table (+3 cases = 4)
    let fallthrough = "function accum(x) { let r = 0; switch (x) { case 1: r += 1; case 2: r += 2; case 3: r += 4; default: r += 8; } return r; }\n";
    assert_eq!(only(Language::JavaScript, fallthrough), (4, 1));

    // JS non-final default fallthrough -> NOT a lookup table (+2 cases = 3)
    let default_fallthrough = "function accum(x) { let r = 0; switch (x) { default: r += 1; case 1: r += 2; break; case 2: r += 4; break; } return r; }\n";
    assert_eq!(only(Language::JavaScript, default_fallthrough), (3, 1));

    // C trailing default without break -> pure lookup table (+1 = 2)
    let c_lookup = "int f(int a) { switch (a) { case 1: b(); break; case 2: c(); break; default: d(); } return 0; }\n";
    assert_eq!(only(Language::C, c_lookup), (2, 1));
}
