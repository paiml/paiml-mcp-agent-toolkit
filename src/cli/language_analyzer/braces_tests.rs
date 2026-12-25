use super::super::{create_analyzer, Language};

/// The name, the first and the last line of each function.
fn functions(language: Language, code: &str) -> Vec<(String, usize, usize)> {
    let found = create_analyzer(language).extract_functions(code);
    let lines = found
        .into_iter()
        .map(|f| (f.name, f.line_start + 1, f.line_end + 1));
    lines.collect()
}

fn expect(language: Language, code: &str, expected: &[(&str, usize, usize)]) {
    let expected = expected
        .iter()
        .map(|(name, first, last)| (name.to_string(), *first, *last));
    assert_eq!(functions(language, code), expected.collect::<Vec<_>>());
}

#[test]
fn go_functions_and_methods_have_their_names() {
    let code = r#"package a
type T struct {
	run func(a int) error
}
func (t *T) Method(a interface{}) (int, error) {
	if a > 1 {
		return 1, nil
	} else if a > 0 {
		go func() { run(func(x int) bool { return true }) }()
	}
	return a, nil
}
func Free(a int,
	b int) map[string]interface{} {
	return b // }
}
func Gen[T any](a T) T { return '}' }
func Text() string {
	return `it's {
http://x`
}
"#;
    let expected = [
        ("Method", 5, 12),
        ("Free", 13, 16),
        ("Gen", 17, 17),
        ("Text", 18, 21),
    ];
    expect(Language::Go, code, &expected);
}
