#![cfg_attr(coverage_nightly, coverage(off))]
//! C and C++, with the parser that `pmat query` uses.

use super::braces::BraceAnalyzer;
use super::types::{FunctionInfo, LanguageAnalyzer};
use crate::cli::analysis::symbol_table::{mask_non_code, CommentSyntax};
use crate::services::agent_context::function_index::helpers::classify_header_language;
use crate::services::complexity::ComplexityMetrics;
use crate::services::semantic::{chunk_code, ChunkType, Language};

/// C language analyzer
pub struct CAnalyzer;

/// C++ language analyzer
pub struct CppAnalyzer;

fn parsed_functions(content: &str, language: Language) -> Vec<FunctionInfo> {
    let chunks = chunk_code(content, language).unwrap_or_default();
    let is_function = |chunk: &crate::services::semantic::CodeChunk| {
        chunk.chunk_type == ChunkType::Function && !chunk.chunk_name.ends_with(" [decl]")
    };
    let functions = chunks.into_iter().filter(is_function);
    let functions = functions.map(|chunk| FunctionInfo {
        name: chunk.chunk_name,
        line_start: chunk.start_line - 1,
        line_end: chunk.end_line - 1,
    });
    let mut functions: Vec<_> = functions.collect();
    // `int EXPORT PREFIX(inflate)(int a) {` stops the parser. The blocks fill the gap.
    for block in BraceAnalyzer::new(false).extract_functions(content) {
        let overlaps =
            |f: &FunctionInfo| f.line_start <= block.line_end && block.line_start <= f.line_end;
        if !functions.iter().any(overlaps) {
            functions.push(block);
        }
    }
    functions.sort_by_key(|function| function.line_start);
    functions
}

impl LanguageAnalyzer for CAnalyzer {
    fn extract_functions(&self, content: &str) -> Vec<FunctionInfo> {
        // A file `.h` can be C++. The words that show it count only in code.
        let code = mask_non_code(content, CommentSyntax::CStyle);
        let language = classify_header_language(&String::from_utf8_lossy(&code));
        parsed_functions(content, language)
    }

    fn estimate_complexity(&self, content: &str, function: &FunctionInfo) -> ComplexityMetrics {
        BraceAnalyzer::new(false).estimate_complexity(content, function)
    }
}

impl LanguageAnalyzer for CppAnalyzer {
    fn extract_functions(&self, content: &str) -> Vec<FunctionInfo> {
        parsed_functions(content, Language::Cpp)
    }

    fn estimate_complexity(&self, content: &str, function: &FunctionInfo) -> ComplexityMetrics {
        BraceAnalyzer::new(false).estimate_complexity(content, function)
    }
}
