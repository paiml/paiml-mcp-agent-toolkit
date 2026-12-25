use super::*;
use tree_sitter::Parser;

/// What `ask` says about the first function in `source`.
fn first(ending: &str, source: &str, ask: fn(Node<'_>, &str) -> String) -> String {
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
    panic!("no function in {source}")
}

/// Its symbols: plain if fixed, `N:` for a name, `V:` for a value.
fn read(ending: &str, source: &str) -> String {
    first(ending, source, |node, source| {
        let show = |token: Token<'_>| match token {
            Token::Fixed(text) => text.to_string(),
            Token::Name(text) => format!("N:{text}"),
            Token::Value(text) => format!("V:{text}"),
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
