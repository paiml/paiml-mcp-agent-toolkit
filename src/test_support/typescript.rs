//! TypeScript read by swc.

use std::sync::Arc;
use swc_common::{FileName, SourceMap};
use swc_ecma_ast::Module;
use swc_ecma_parser::{lexer::Lexer, Parser, StringInput, Syntax, TsSyntax};

/// The syntax tree of `code`. `tsx` allows JSX in it.
pub(crate) fn parse_typescript(code: &str, tsx: bool) -> Module {
    let source_map = Arc::new(SourceMap::default());
    let source_file =
        source_map.new_source_file(FileName::Custom("test.ts".into()).into(), code.to_string());

    let lexer = Lexer::new(
        Syntax::Typescript(TsSyntax {
            tsx,
            decorators: true,
            dts: false,
            no_early_errors: true,
            disallow_ambiguous_jsx_like: true,
        }),
        Default::default(),
        StringInput::from(&*source_file),
        None,
    );

    let mut parser = Parser::new_from(lexer);
    parser.parse_module().expect("Failed to parse TypeScript")
}
