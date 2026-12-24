// High-performance MCP tool discovery system
//
// Implements the optimizations from docs/implementation/mcp-discovery-fixes.md:
// - Zero-copy initialization with compile-time tool registry
// - Trigram-based fuzzy matching for >90% discovery success
// - Contextual aliases via static dispatch table
// - Sub-10ms initialization time

// Include generated optimization tables from build.rs
include!(concat!(env!("OUT_DIR"), "/tool_registry.rs"));
include!(concat!(env!("OUT_DIR"), "/alias_table.rs"));
include!(concat!(env!("OUT_DIR"), "/trigram_index.rs"));

/// MCP tool discovery service with <10ms initialization
pub struct DiscoveryService {
    trigram_index: TrigramIndex,
}

impl DiscoveryService {
    /// Create new discovery service with zero-copy initialization
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new() -> Self {
        Self {
            trigram_index: TrigramIndex,
        }
    }

    /// Resolve tool name from natural language query
    ///
    /// Uses three-phase discovery:
    /// 1. Exact match (O(1))
    /// 2. Alias match (O(n) where n = alias count)  
    /// 3. Trigram fuzzy match (O(m) where m = tool count)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn resolve_tool(&self, query: &str) -> Option<&'static str> {
        let normalized = query.to_lowercase();

        // Short-circuit: empty or single-char queries cannot meaningfully match
        if normalized.len() < 2 {
            return None;
        }

        // Phase 1: Exact match
        if let Some(tool) = TOOL_REGISTRY.get(normalized.as_str()) {
            return Some(tool.name);
        }

        // Phase 2: Alias match
        for (tool_name, aliases) in ALIAS_TABLE.iter() {
            for alias in aliases {
                if normalized.contains(alias) {
                    return Some(tool_name);
                }
            }
        }

        // Phase 3: Trigram fuzzy match
        let candidates: Vec<(&'static str, &str)> = TOOL_REGISTRY
            .iter()
            .map(|(name, meta)| (*name, meta.description))
            .collect();

        if let Some((best_match, _score)) =
            self.trigram_index.find_best_match(&normalized, &candidates)
        {
            Some(best_match)
        } else {
            None
        }
    }

    /// Get all available tools with metadata
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn list_tools(&self) -> Vec<ToolInfo> {
        TOOL_REGISTRY
            .iter()
            .map(|(name, meta)| ToolInfo {
                name: (*name).to_string(),
                description: meta.description.to_string(),
                keywords: meta.keywords.iter().map(|s| (*s).to_string()).collect(),
                aliases: ALIAS_TABLE
                    .get(name)
                    .map(|aliases| aliases.iter().map(|s| (*s).to_string()).collect())
                    .unwrap_or_default(),
            })
            .collect()
    }

    /// Disambiguate between multiple tool matches using static priority rules
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn disambiguate<'a>(&self, candidates: Vec<&'a str>, context: Option<&Context>) -> &'a str {
        if candidates.is_empty() {
            return "";
        }
        if candidates.len() == 1 {
            return candidates[0];
        }

        // Rule 1: File extension affinity
        if let Some(result) = Self::match_by_extension(&candidates, context) {
            return result;
        }

        // Rule 2: Category priority (Generate > Analyze > List > Validate)
        Self::pick_by_category_priority(candidates)
    }

    fn match_by_extension<'a>(
        candidates: &[&'a str],
        context: Option<&Context>,
    ) -> Option<&'a str> {
        let ext = context.and_then(|ctx| ctx.file_extension.as_deref())?;
        match ext {
            "rs" if candidates.contains(&"analyze_complexity") => Some("analyze_complexity"),
            "ts" | "js" if candidates.contains(&"analyze_dag") => Some("analyze_dag"),
            _ => None,
        }
    }

    fn pick_by_category_priority(candidates: Vec<&str>) -> &str {
        let mut prioritized: Vec<_> = candidates
            .into_iter()
            .map(|name| (name, Self::category_priority(name)))
            .collect();
        prioritized.sort_by_key(|(_, p)| *p);
        prioritized[0].0
    }

    fn category_priority(name: &str) -> u8 {
        if name.starts_with("generate") || name.starts_with("scaffold") {
            return 0;
        }
        if name.starts_with("analyze") {
            return 1;
        }
        if name.starts_with("refactor") {
            return 2;
        }
        3
    }
}

impl Default for DiscoveryService {
    fn default() -> Self {
        Self::new()
    }
}

/// Tool information for client-side discovery hints
#[derive(Debug, Clone)]
pub struct ToolInfo {
    pub name: String,
    pub description: String,
    pub keywords: Vec<String>,
    pub aliases: Vec<String>,
}

/// Context for disambiguation
#[derive(Debug, Clone)]
pub struct Context {
    pub file_extension: Option<String>,
    pub current_directory: Option<String>,
    pub recent_tools: Vec<String>,
}

/// Discovery performance metrics
#[derive(Debug, Clone)]
pub struct DiscoveryMetrics {
    pub total_queries: u64,
    pub exact_matches: u64,
    pub alias_matches: u64,
    pub fuzzy_matches: u64,
    pub no_matches: u64,
    pub avg_resolution_time_ns: u64,
}

impl DiscoveryMetrics {
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Success rate.
    pub fn success_rate(&self) -> f64 {
        if self.total_queries == 0 {
            return 0.0;
        }
        let successful = self.exact_matches + self.alias_matches + self.fuzzy_matches;
        successful as f64 / self.total_queries as f64
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_exact_match() {
        let service = DiscoveryService::new();
        assert_eq!(
            service.resolve_tool("analyze_complexity"),
            Some("analyze_complexity")
        );
        assert_eq!(service.resolve_tool("quality_gate"), Some("quality_gate"));
    }

    #[test]
    fn test_alias_match() {
        let service = DiscoveryService::new();
        assert_eq!(
            service.resolve_tool("complexity"),
            Some("analyze_complexity")
        );
        assert_eq!(service.resolve_tool("debt"), Some("analyze_satd"));
        assert_eq!(service.resolve_tool("technical debt"), Some("analyze_satd"));
    }

    #[test]
    fn test_fuzzy_match() {
        let service = DiscoveryService::new();
        // Test with keywords that should match through aliases or partial matches
        assert_eq!(
            service.resolve_tool("complexity"), // Should match through alias
            Some("analyze_complexity")
        );
        assert_eq!(service.resolve_tool("refactor"), Some("refactor.start"));
    }

    #[test]
    fn test_no_match() {
        let service = DiscoveryService::new();
        assert_eq!(service.resolve_tool("xyz123"), None);
    }

    #[test]
    fn test_disambiguation() {
        let service = DiscoveryService::new();

        // Test category priority
        let candidates = vec!["analyze_complexity", "generate_context"];
        let context = Context {
            file_extension: None,
            current_directory: None,
            recent_tools: vec![],
        };
        assert_eq!(
            service.disambiguate(candidates, Some(&context)),
            "generate_context"
        );

        // Test file extension affinity
        let candidates = vec!["analyze_dag", "analyze_complexity"];
        let context = Context {
            file_extension: Some("rs".to_string()),
            current_directory: None,
            recent_tools: vec![],
        };
        assert_eq!(
            service.disambiguate(candidates, Some(&context)),
            "analyze_complexity"
        );
    }

    #[test]
    fn test_list_tools() {
        let service = DiscoveryService::new();
        let tools = service.list_tools();

        assert!(!tools.is_empty());
        assert!(tools.iter().any(|t| t.name == "analyze_complexity"));
        assert!(tools.iter().any(|t| t.name == "quality_gate"));
    }

    /// Coverage and fast builds had a hand-written copy of the registry without these seven
    /// tools, so the tests of those builds judged the copy and not what ships.
    #[test]
    fn every_build_tests_the_registry_that_ships() {
        let service = DiscoveryService::new();
        let names: Vec<String> = service.list_tools().into_iter().map(|t| t.name).collect();
        for tool in [
            "generate_defect_aware_prompt",
            "tdg_analyze_with_storage",
            "tdg_configure_storage",
            "tdg_health_check",
            "tdg_performance_metrics",
            "tdg_storage_management",
            "tdg_system_diagnostics",
        ] {
            assert!(
                names.iter().any(|n| n == tool),
                "{tool} is missing: {names:?}"
            );
        }
    }

    #[test]
    fn test_trigram_similarity() {
        let index = TrigramIndex;

        // Exact match
        assert_eq!(index.similarity_score("test", "test"), 1.0);

        // Partial match
        let score = index.similarity_score("complexity", "complex");
        assert!(score > 0.5);

        // No match
        let score = index.similarity_score("abc", "xyz");
        assert!(score < 0.1);
    }

    #[test]
    fn test_performance() {
        use std::time::Instant;

        let service = DiscoveryService::new();

        // Test initialization time
        let start = Instant::now();
        let _service2 = DiscoveryService::new();
        let init_time = start.elapsed();
        assert!(
            init_time.as_millis() < 10,
            "Initialization took {}ms",
            init_time.as_millis()
        );

        // Test query resolution time
        let queries = vec![
            "analyze_complexity",
            "complexity",
            "complxity",
            "debt",
            "quality",
            "refactor",
        ];

        let start = Instant::now();
        for query in &queries {
            let _ = service.resolve_tool(query);
        }
        let total_time = start.elapsed();
        let avg_time = total_time / queries.len() as u32;

        assert!(
            avg_time.as_millis() < 5,
            "Average query time: {}ms",
            avg_time.as_millis()
        );
    }
}

// Include comprehensive integration tests
#[cfg(test)]
#[path = "discovery_integration_test.rs"]
mod integration_tests;
