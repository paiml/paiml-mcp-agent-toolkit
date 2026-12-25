impl DeadCodeAnalyzer {
    /// Default capacity for small to medium projects
    pub const DEFAULT_CAPACITY: usize = 100_000;

    /// Create a new dead code analyzer
    ///
    /// # Examples
    ///
    /// ```
    /// use pmat::services::dead_code_analyzer::DeadCodeAnalyzer;
    ///
    /// let analyzer = DeadCodeAnalyzer::new(1000);
    /// // Analyzer is ready to analyze up to 1000 nodes
    /// ```
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new(total_nodes: usize) -> Self {
        Self {
            reachability: Arc::new(RwLock::new(HierarchicalBitSet::new(total_nodes))),
            references: Arc::new(RwLock::new(CrossLangReferenceGraph::new())),
            vtable_analysis: Arc::new(RwLock::new(VTableResolver::new())),
            coverage_map: None,
            entry_points: Arc::new(RwLock::new(HashSet::new())),
        }
    }

    #[inline]
    /// Perform dead code analysis on a dependency graph
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn analyze_dependency_graph(&mut self, dag: &DependencyGraph) -> DeadCodeReport {
        // Phase 1: Build reference graph from dependency graph
        self.build_reference_graph_from_dep_graph(dag);

        // Phase 2: Resolve dynamic dispatch
        self.resolve_dynamic_calls();

        // Phase 3: Mark reachable from entry points
        self.mark_reachable_vectorized();

        // Phase 4: Classify dead code by type for dependency graph
        self.classify_dead_code_from_dep_graph(dag)
    }
}
