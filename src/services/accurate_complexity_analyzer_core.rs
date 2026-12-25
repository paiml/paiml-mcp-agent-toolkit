// Included from accurate_complexity_analyzer.rs — NO use imports or #! attributes

impl AccurateComplexityAnalyzer {
    /// Analyze a single Rust file
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub async fn analyze_file(&self, path: &Path) -> Result<FileComplexityResult> {
        let content = tokio::fs::read_to_string(path).await?;
        let ast = syn::parse_file(&content)?;

        // Measured spans (start AND end) for every function in the source text.
        let mut line_map = build_function_line_map(&content);
        let total_lines = line_map.total_lines();

        let mut functions = Vec::new();

        // Every function, not just the free ones: methods in `impl` blocks,
        // trait default methods and functions inside inline `mod` blocks all
        // used to be invisible here, so idiomatic Rust measured as 0 functions.
        for func in collect_functions(&ast.items) {
            // Spans are consumed in textual order so duplicate names in
            // different scopes don't all collapse onto the first one.
            let span = line_map.take(&func.name).unwrap_or(LineSpan::UNKNOWN);
            functions.push(self.measure_discovered(&func, span));
        }

        Ok(FileComplexityResult {
            functions,
            file_path: path.display().to_string(),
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
