#![cfg_attr(coverage_nightly, coverage(off))]
//! Column-oriented storage and AST DAG structures for SIMD operations.

use super::node::UnifiedAstNode;
use super::types::NodeKey;

/// Column-oriented storage for SIMD operations
pub struct ColumnStore<T> {
    data: Vec<T>,
}

impl<T: Clone> ColumnStore<T> {
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Create a new instance.
    pub fn new(capacity: usize) -> Self {
        Self {
            data: Vec::with_capacity(capacity),
        }
    }

    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Add an element.
    pub fn push(&mut self, item: T) -> NodeKey {
        let key = self.data.len() as NodeKey;
        self.data.push(item);
        key
    }

    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Get a value from storage by key.
    pub fn get(&self, key: NodeKey) -> Option<&T> {
        self.data.get(key as usize)
    }

    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Return the number of elements.
    pub(crate) fn len(&self) -> usize {
        self.data.len()
    }
}

/// AST DAG structure for efficient traversal and analysis
pub struct AstDag {
    /// Columnar storage for SIMD operations
    pub nodes: ColumnStore<UnifiedAstNode>,

    /// Incremental update tracking
    pub dirty_nodes: std::collections::BTreeSet<NodeKey>,

    /// Generation counter for cache invalidation
    pub generation: std::sync::atomic::AtomicU32,
}

impl Default for AstDag {
    fn default() -> Self {
        Self::new()
    }
}

impl AstDag {
    /// Creates a new AST DAG with default configuration.
    ///
    /// Initializes an empty DAG with:
    /// - Column store with 10,000 initial node capacity
    /// - Empty set for dirty node tracking
    /// - Generation counter starting at 0
    /// - Default language parsers
    ///
    /// # Performance Characteristics
    ///
    /// - Memory: ~40MB initial allocation for node storage
    /// - Insertion: O(1) amortized with occasional reallocation
    /// - Lookup: O(1) by node key
    /// - Dirty tracking: O(1) insertion/removal with compressed bitmaps
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn new() -> Self {
        Self {
            nodes: ColumnStore::new(10000), // Initial capacity
            dirty_nodes: std::collections::BTreeSet::new(),
            generation: std::sync::atomic::AtomicU32::new(0),
        }
    }

    /// Adds a new node to the DAG and returns its unique key.
    ///
    /// The node is automatically marked as dirty and the generation
    /// counter is incremented for cache invalidation.
    ///
    /// # Performance
    ///
    /// - Time: O(1) amortized, O(n) worst case during reallocation
    /// - Space: Constant overhead per node
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn add_node(&mut self, node: UnifiedAstNode) -> NodeKey {
        let key = self.nodes.push(node);
        self.dirty_nodes.insert(key);
        self.generation
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        key
    }
}
