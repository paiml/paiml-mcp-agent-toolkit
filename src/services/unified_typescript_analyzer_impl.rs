// Included by unified_typescript_analyzer.rs — do NOT add `use` or `#!` attributes here.

impl UnifiedTypeScriptAnalyzer {
    /// Create new analyzer for a file
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn new(file_path: PathBuf) -> Self {
        Self {
            file_path,
            #[cfg(test)]
            parse_count: AtomicUsize::new(0),
        }
    }

    /// Get the file path being analyzed
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn file_path(&self) -> &Path {
        &self.file_path
    }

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

        // 2. Parse ONCE with SWC
        #[cfg(feature = "typescript-ast-swc")]
        let syntax_tree = self.parse_typescript(&content)?;

        // 3. Extract AST items using existing EnhancedTypeScriptVisitor
        #[cfg(feature = "typescript-ast-swc")]
        let ast_items = self.extract_ast_items(&syntax_tree);
        #[cfg(not(feature = "typescript-ast-swc"))]
        let ast_items = {
            let filename = self.file_path.display().to_string();
            let lang = if filename.ends_with(".js")
                || filename.ends_with(".jsx")
                || filename.ends_with(".mjs")
            {
                crate::ast::core::Language::JavaScript
            } else {
                crate::ast::core::Language::TypeScript
            };
            crate::ast::languages::typescript::treesitter_visitor::extract_ast_items(
                &content, &filename, lang,
            )
        };

        // 4. Measure each function, with the counter behind `pmat analyze complexity`
        let file_metrics = analyze_with_heuristics(&self.file_path, &content, Language::TypeScript)
            .map_err(|e| AnalysisError::Parse(e.to_string()))?;

        Ok(UnifiedAnalysis {
            ast_items,
            file_metrics,
            parsed_at: std::time::Instant::now(),
        })
    }

    /// Parse TypeScript/JavaScript with SWC
    #[cfg(feature = "typescript-ast-swc")]
    fn parse_typescript(&self, content: &str) -> Result<Module, AnalysisError> {
        let source_map = Lrc::new(SourceMap::default());
        let source_file = source_map.new_source_file(
            Lrc::new(FileName::Custom(self.file_path.display().to_string())),
            content.to_owned(),
        );

        let lexer = Lexer::new(
            Syntax::Typescript(TsSyntax {
                tsx: self
                    .file_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e == "tsx")
                    .unwrap_or(false),
                decorators: true,
                dts: false,
                no_early_errors: false,
                disallow_ambiguous_jsx_like: false,
            }),
            Default::default(),
            StringInput::from(&*source_file),
            None,
        );

        let mut parser = Parser::new_from(lexer);
        parser
            .parse_module()
            .map_err(|e| AnalysisError::Parse(format!("SWC parse error: {:?}", e)))
    }

    /// Get parse count (test-only, for verifying single parse)
    #[cfg(test)]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn parse_count(&self) -> usize {
        self.parse_count.load(Ordering::SeqCst)
    }

    /// Extract AST items from parsed TypeScript/JavaScript module
    #[cfg(feature = "typescript-ast-swc")]
    fn extract_ast_items(&self, module: &Module) -> Vec<AstItem> {
        let visitor = EnhancedTypeScriptVisitor::new(&self.file_path);
        visitor.extract_items(module)
    }
}
