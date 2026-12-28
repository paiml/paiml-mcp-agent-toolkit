// Included from accurate_complexity_analyzer.rs — NO use imports or #! attributes

impl AccurateComplexityAnalyzer {
    /// Analyze a single Rust file
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub async fn analyze_file(&self, path: &Path) -> Result<FileComplexityResult> {
        let content = tokio::fs::read_to_string(path).await?;
        let ast = syn::parse_file(&content)?;

        // Every function, not just the free ones: methods in `impl` blocks,
        // trait default methods and functions inside inline `mod` blocks all
        // used to be invisible here, so idiomatic Rust measured as 0 functions.
        let found = collect_functions(&ast.items);
        let functions = found
            .iter()
            .zip(spans_of(&found, &content))
            .map(|(func, span)| self.measure_discovered(func, span))
            .collect();
        let total_lines = content.lines().count() as u32;

        Ok(FileComplexityResult {
            functions,
            file_path: path.display().to_string(),
            total_lines,
        })
    }

    /// Measure one discovered function body, wherever it was declared.
    fn measure_discovered(&self, func: &DiscoveredFn<'_>, span: LineSpan) -> FunctionMetrics {
        let suppressed = self.respect_annotations && self.has_suppress_annotation(func.attrs);

        let complexity = measure_block(&func.name, func.block);

        FunctionMetrics {
            name: func.name.clone(),
            cyclomatic_complexity: complexity.cyclomatic,
            cognitive_complexity: complexity.cognitive,
            max_nesting: complexity.max_nesting,
            suppressed,
            line_start: span.start,
            line_end: span.end,
        }
    }

    /// Check if function has suppression annotation
    fn has_suppress_annotation(&self, attrs: &[Attribute]) -> bool {
        attrs.iter().any(|attr| {
            // Check if it's an allow attribute
            if attr.path().is_ident("allow") {
                // Check if it contains complex_function
                // In syn 2.0, we need to parse the token stream differently
                let tokens_str = attr
                    .meta
                    .require_list()
                    .map(|list| list.tokens.to_string())
                    .unwrap_or_default();
                tokens_str.contains("complex_function")
            } else {
                false
            }
        })
    }
}
