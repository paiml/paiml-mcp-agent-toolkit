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
fn c_functions_in_every_layout() {
    let code = r#"#define X(a) do { a; } while (0)
static const struct s all[] = { X(1), { 0 } };
int decl(int a);
unsigned long *find(struct s *p,
                    int b)
{
	if (b) {
		return '{';
	} else if (p) {
		for (;;) { }
	}
	return 0;
}
int one(void) { return 1; }
"#;
    expect(Language::C, code, &[("find", 4, 13), ("one", 14, 14)]);
}

/// The parser reads the first one. At the second one it gives up, also for what comes after it.
/// The macro before it has no `;` at its end, and its `while` is no function.
#[test]
fn c_functions_whose_name_is_a_macro() {
    let code = "long PREFIX(mark)(int a) {\n    return a;\n}\n\
                #define LOAD() \\\n    do { \\\n        a = 1; \\\n    } while (0)\n\
                int32_t EXPORT PREFIX(sync)(PREFIX3(stream) *a, int b) {\n    switch (b) {\n    \
                case 1: if (a) { return 2; } else if (b == 2) { return 3; }\n    }\n    return 1;\n}\n\
                static int next(int a) {\n    return a;\n}\n";
    let expected = [
        ("PREFIX(mark)", 1, 3),
        ("PREFIX(sync)", 8, 13),
        ("next", 14, 16),
    ];
    expect(Language::C, code, &expected);
}

/// `Language::C` is also the language of every file `.h`.
#[test]
fn cpp_methods_in_a_header() {
    let code = "namespace a {\nclass A {\n public:\n  explicit A(int a) : a_(a) {}\n  \
                int in() const { return a_; }\n};\n}\n";
    expect(Language::C, code, &[("a::A::A", 4, 4), ("a::A::in", 5, 5)]);
}

#[test]
fn cpp_functions_inside_and_outside_of_a_class() {
    let code = "class A\n{\n  int in(int a)\n  {\n    if (a) { go(); }\n    return a;\n  }\n  \
                int out(int a);\n};\nint A::out(int a) {\n  return a;\n}\nint alone(int a) { return a; }\n";
    let expected = [("A::in", 3, 7), ("A::out", 10, 12), ("alone", 13, 13)];
    expect(Language::CPP, code, &expected);
}

#[test]
fn java_methods_and_no_blocks() {
    let code = r#"public class A {
    @Get(path = "/x", names = {"a", "{"})
    public A(int a) {
        this.a = a;
    }
    @Override
    public <T> Map<T, List<T>> all(final int a,
            int b) throws IOException, B
    {
        int[] n = { F(1), 2 };
        if (a > 1) {
            return null;
        } else if (b > 1) {
            run(() -> { go(); });
        }
        try { go(); } catch (Exception e) { return new Thread(x) { public void run() { } }; }
        synchronized (this) { return switch (a) { case B(int c) -> { yield 1; } default -> 2; }; }
    }
    static int[] nums() { return null; }
}
"#;
    let expected = [
        ("A", 3, 5),
        ("all", 7, 18),
        ("run", 16, 16),
        ("nums", 19, 19),
    ];
    expect(Language::Java, code, &expected);
}

#[test]
fn csharp_methods_with_the_brace_on_the_next_line() {
    let code = r#"public record P(int A) { }
public class A
{
    [Get("x")]
    public async Task<(int, int)> All<T>(int a) where T : new()
    {
        if (a > 1)
        {
            items.ForEach(x => { Go(); });
        }
        foreach (var x in y)
        {
            using (var z = F()) lock (z) { Go(); }
        }
        return new A(a) { B = 1 };
    }
    #region it's {
    public A(int a) : base(a)
    {
    }
    #endregion
    public (int, int) Pair(int a) => (a, a + 1);
    public static A operator +(A a, A b) => a;
    public int Prop { get; set; }
    void IFoo.Bar() => Go(x => { Go(); });
}
"#;
    let expected = [
        ("All", 5, 16),
        ("A", 18, 20),
        ("Pair", 22, 22),
        ("operator +", 23, 23),
        ("Bar", 25, 25),
    ];
    expect(Language::CSharp, code, &expected);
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
