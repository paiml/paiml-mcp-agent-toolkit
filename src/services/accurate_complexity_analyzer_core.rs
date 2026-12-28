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
            total_lines,
        })
    }

    /// Measure one discovered function body, wherever it was declared.
    fn measure_discovered(&self, func: &DiscoveredFn<'_>, span: LineSpan) -> FunctionMetrics {
        let complexity = measure_block(&func.name, func.block);

        FunctionMetrics {
            name: func.name.clone(),
            cyclomatic_complexity: complexity.cyclomatic,
            cognitive_complexity: complexity.cognitive,
            max_nesting: complexity.max_nesting,
            line_start: span.start,
            line_end: span.end,
        }
    }
}
