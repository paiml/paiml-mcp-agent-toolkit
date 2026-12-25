#![cfg_attr(coverage_nightly, coverage(off))]
//! TypeScript language parsing strategy

use anyhow::Result;
use async_trait::async_trait;
use std::path::Path;

#[cfg(feature = "typescript-ast-swc")]
use swc_common::{FileName, SourceMap};
#[cfg(feature = "typescript-ast-swc")]
use swc_ecma_ast::Module;
#[cfg(feature = "typescript-ast-swc")]
use swc_ecma_parser::{lexer::Lexer, Parser, StringInput, Syntax};

use super::super::LanguageStrategy;
use crate::ast::core::{AstDag, AstKind, Language, NodeFlags, UnifiedAstNode};

#[cfg(feature = "typescript-ast-swc")]
use super::visitor::TypeScriptAstVisitor;

/// TypeScript language parsing strategy
pub struct TypeScriptStrategy;

impl Default for TypeScriptStrategy {
    fn default() -> Self {
        Self::new()
    }
}

impl TypeScriptStrategy {
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Create a new instance.
    pub fn new() -> Self {
        Self
    }

    #[cfg(feature = "typescript-ast-swc")]
    fn parse_module(&self, content: &str, filename: &str) -> Result<Module> {
        let source_map = SourceMap::default();
        let source_file = source_map.new_source_file(
            FileName::Custom(filename.to_string()).into(),
            content.to_string(),
        );

        // In swc 24.x, Syntax::Typescript takes a direct config
        let syntax = if filename.ends_with(".tsx") {
            Syntax::Typescript(swc_ecma_parser::TsSyntax {
                tsx: true,
                decorators: true,
                ..Default::default()
            })
        } else if filename.ends_with(".ts") {
            Syntax::Typescript(swc_ecma_parser::TsSyntax {
                tsx: false,
                decorators: true,
                ..Default::default()
            })
        } else {
            // JavaScript
            Syntax::Es(swc_ecma_parser::EsSyntax {
                decorators: true,
                ..Default::default()
            })
        };

        let lexer = Lexer::new(
            syntax,
            Default::default(),
            StringInput::from(&*source_file),
            None,
        );

        let mut parser = Parser::new_from(lexer);
        parser
            .parse_module()
            .map_err(|e| anyhow::anyhow!("TypeScript parse error: {e:?}"))
    }

    #[cfg(feature = "typescript-ast-swc")]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub(crate) fn convert_to_dag(&self, module: &Module, language: Language) -> AstDag {
        let mut dag = AstDag::new();
        let mut visitor = TypeScriptAstVisitor::new(&mut dag, language);
        visitor.visit_module(module);
        dag
    }
}

#[async_trait]
impl LanguageStrategy for TypeScriptStrategy {
    async fn parse_file(&self, path: &Path, content: &str) -> Result<AstDag> {
        let filename = path.display().to_string();
        #[cfg(feature = "typescript-ast-swc")]
        {
            let module = self.parse_module(content, &filename)?;
            Ok(self.convert_to_dag(&module, Language::TypeScript))
        }
        #[cfg(not(feature = "typescript-ast-swc"))]
        {
            super::treesitter_visitor::parse_to_dag(content, &filename, Language::TypeScript)
        }
    }
}
