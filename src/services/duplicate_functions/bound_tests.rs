use super::super::tokens::{grammar, tests::first};
use super::*;

/// The declared names, sorted.
fn names(ending: &str, source: &str) -> String {
    assert!(grammar(ending).is_some(), "{ending}");
    first(ending, source, |node, source| {
        let mut names: Vec<_> = bound(node, source).into_iter().collect();
        names.sort_unstable();
        names.join(" ")
    })
}

#[test]
fn parameters_and_variables_are_declared_and_the_rest_is_not() {
    let rust = "fn f(a: A, (b, c): B) { let d = g(e); for h in i {} if let Some(j) = k {} \
                match l { M { n: o } if p => q, r::S(t) => u } v.map(|w| w + x); }";
    let python =
        "def f(a, b=c, *d, e: g = 1):\n    h = i\n    j.k = l\n    m[n] = o\n    p, q = r\n    \
                  for s in t:\n        [u for u in v]\n    with w as x:\n        y(lambda z: 0)\n    class A:\n        a1 = 1\n";
    let script = "function f(a, b = c, { d: e }, ...g) { const h = i; let [j, k] = l; \
                  for (const m of n) {} o.map((p) => q); r.map(s => t); try {} catch (u) {} }";
    let cpp = "int f(int a, A *b, int c[D]) { int d = e; for (auto g : h) {} i = j; int k[l]; }";
    let lua = "function f(a, ...)\n local b, c = d, e\n for k, v in pairs(g) do end\n \
               for i = h, j do end\n l = m\n n.o = p\nend";
    let go =
        "func f(a, b int, c ...int) { d, e := g(h); for i, j := range k {}; var l = m; n = o }";
    let cases = [
        ("rs", rust, "a b c d h j o t w"),
        ("py", python, "a b d e h p q s u x z"),
        ("js", script, "a b e g h j k m p s u"),
        ("ts", script, "a b e g h j k m p s u"),
        ("cpp", cpp, "a b c d g k"),
        ("lua", lua, "a b c i k v"),
        #[cfg(feature = "go-ast")]
        ("go", go, "a b c d e i j l"),
    ];
    for (ending, source, declared) in cases {
        assert_eq!(names(ending, source), declared, "{ending}");
    }
    let _ = go;
}
