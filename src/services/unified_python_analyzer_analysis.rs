impl UnifiedPythonAnalyzer {
    /// Analyze file with single parse
    ///
    /// This is the core GREEN phase implementation: minimal but correct.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub async fn analyze(&self) -> Result<UnifiedAnalysis, AnalysisError> {
        // Track parse count for testing
        #[cfg(test)]
        {
            self.parse_count.fetch_add(1, Ordering::SeqCst);
        }

        // 1. Read file content (single I/O operation)
        let content = tokio::fs::read_to_string(&self.file_path)
            .await
            .map_err(AnalysisError::Io)?;

        // 2. Parse ONCE with tree-sitter-python
        #[cfg(feature = "python-ast")]
        let tree = self.parse_python(&content)?;

        // 3. Extract AST items using tree-sitter
        #[cfg(feature = "python-ast")]
        let ast_items = self.extract_ast_items(&tree, &content);
        #[cfg(not(feature = "python-ast"))]
        let ast_items = Vec::new();

        // 4. Measure each function, with the counter behind `pmat analyze complexity`
        let file_metrics = analyze_with_heuristics(&self.file_path, &content, Language::Python)
            .map_err(|e| AnalysisError::Parse(e.to_string()))?;

        Ok(UnifiedAnalysis {
            ast_items,
            file_metrics,
            parsed_at: std::time::Instant::now(),
        })
    }
}
