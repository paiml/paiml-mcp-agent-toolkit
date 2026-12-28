use super::*;
use tree_sitter::Parser;

/// What `ask` says about the first function in `source`.
pub(in super::super) fn first(
    ending: &str,
    source: &str,
    ask: fn(Node<'_>, &str) -> String,
) -> String {
    let (language, kinds) = grammar(ending).expect("a parser");
    let mut parser = Parser::new();
    parser.set_language(&language).expect("the language");
    let tree = parser.parse(source, None).expect("a tree");
    let mut open = vec![tree.root_node()];
    while let Some(node) = open.pop() {
        if kinds.contains(&node.kind()) {
            return ask(node, source);
        }
        open.extend(
            (0..node.child_count() as u32)
                .rev()
                .filter_map(|i| node.child(i)),
        );
    }
    unreachable!("no function in {source}")
}

/// Its symbols: plain if fixed, `N:` for a name, `V:` for a value.
fn read(ending: &str, source: &str) -> String {
    first(ending, source, |node, source| {
        let show = |token: Token<'_>| match token {
            Token::Fixed(text) => text.to_string(),
            Token::Name(text) => format!("N:{text}"),
            Token::Value(_, text) => format!("V:{text}"),
        };
        let symbols = tokens(node, source, name_of(node)).into_iter().map(show);
        symbols.collect::<Vec<_>>().join(" ")
    })
}

#[test]
fn variables_and_values_may_differ_and_everything_else_is_fixed() {
    let rust =
        "pub fn f(x: &Item) -> bool { let y = x.size + 2; /* no */ Kind::A.is(y, \"a\") && f(x) }";
    assert_eq!(
        read("rs", rust),
        "fn @self ( N:x : & Item ) -> bool { let N:y = N:x . size + V:2 ; \
         Kind :: A . is ( N:y , V:\"a\" ) && @self ( N:x ) }"
    );
}

#[test]
fn the_name_of_an_argument_belongs_to_the_called_function() {
    let python = "def f(x):\n    return g(width=x, *x) + f\"{x} of 3\"\n";
    assert_eq!(
        read("py", python),
        "def @self ( N:x ) : return g ( width = N:x , * N:x ) + f\" { N:x } V: of 3 \""
    );
}

#[test]
fn c_hides_the_name_in_its_declarators() {
    let c = "static int *f(int *x) { return x->next ? f(x->next) : 0; }";
    assert_eq!(
        read("c", c),
        "static int * @self ( int * N:x ) { return N:x -> next ? @self ( N:x -> next ) : V:0 ; }"
    );
}

#[test]
fn an_unknown_ending_has_no_parser() {
    assert!(grammar("kt").is_none());
}

#[test]
fn an_unnamed_function_has_the_name_it_is_assigned_to() {
    let name = |node: Node<'_>, source: &str| {
        let name = assigned_name(node).map(|n| source[n.byte_range()].to_string());
        name.unwrap_or_default()
    };
    assert_eq!(first("js", "const total = (a) => a;", name), "total");
    assert_eq!(first("js", "x = { sum: (a) => a };", name), "sum");
    assert_eq!(first("js", "run((a) => a);", name), "");
}

#[test]
fn only_a_name_that_the_function_declares_may_differ() {
    let rust = "fn f(x: X) { let y = x.y; x.map(parse_a); y(LIMIT) }";
    assert_eq!(
        read("rs", rust),
        "fn @self ( N:x : X ) { let N:y = N:x . y ; N:x . map ( parse_a ) ; N:y ( LIMIT ) }"
    );
}

#[cfg(feature = "go-ast")]
#[test]
fn a_function_or_a_struct_in_go_is_no_value() {
    let go = "func f() { run(\"a\", func(n int) { g(n + 1) }, User{Name: 'x'}) }";
    assert_eq!(
        read("go", go),
        "func @self ( ) { run ( V:\"a\" , func ( N:n int ) { g ( N:n + V:1 ) } , \
         User { Name : V:'x' } ) }"
    );
}

#[test]
fn bytes_are_not_a_text() {
    for (ending, function) in [
        ("py", "def f():\n    return b'a', 'b', Rb'c', r'd'\n"),
        ("rs", "fn f() { g(b\"a\", \"b\", br\"c\", r\"d\") }"),
    ] {
        let sorts = first(ending, function, |node, source| {
            let sort = |token: Token<'_>| match token {
                Token::Value(sort, _) => Some(sort),
                _ => None,
            };
            let sorts = tokens(node, source, name_of(node)).into_iter();
            sorts.filter_map(sort).collect::<Vec<_>>().join(" ")
        });
        assert_eq!(sorts, "#bytes #text #bytes #text", "{ending}");
    }
}

#[test]
fn the_text_around_code_in_a_text_is_a_value() {
    let script = "function f(x) { return `a ${x} b`; }";
    assert_eq!(
        read("js", script),
        "function @self ( N:x ) { return ` V:a  ${ N:x } V: b ` ; }"
    );
}
