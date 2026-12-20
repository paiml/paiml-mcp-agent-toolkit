#![cfg_attr(coverage_nightly, coverage(off))]
// Community detection algorithms using Louvain method (aprender v0.5.0)
// Following Newman-Girvan modularity optimization
// Implements Task 4.3 (Phase 4: Graph Migration)

use super::*;
use std::collections::HashMap;

#[derive(Debug, Clone)]
/// Louvain detector.
pub struct LouvainDetector {
    pub resolution: f64,
    pub max_iterations: usize,
}

impl Default for LouvainDetector {
    fn default() -> Self {
        LouvainDetector {
            resolution: 1.0,
            max_iterations: 100,
        }
    }
}

impl LouvainDetector {
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Create a new instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// With resolution.
    pub fn with_resolution(mut self, resolution: f64) -> Self {
        self.resolution = resolution;
        self
    }

    /// Detect communities using `trueno_graph::louvain` (sovereign CSR graph engine, `#2630`).
    ///
    /// Community IDs are canonicalized by each community's minimum node ID so
    /// assignments are deterministic across runs. Modularity matches `trueno_graph::louvain`
    /// directly (note: exact partition IDs may differ from earlier `aprender::graph` releases).
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn detect_communities(&mut self, graph: &UndirectedGraph) -> Vec<usize> {
        let n = graph.node_count();
        if n == 0 {
            return Vec::new();
        }
        let Some(csr) = build_undirected_csr(graph) else {
            return (0..n).collect();
        };
        let Ok(res) = trueno_graph::louvain(&csr) else {
            return (0..n).collect();
        };
        canonicalize_louvain_assignments(n, res.communities)
    }

    /// Calculate modularity of community assignment
    /// Complexity: 9 (edge iteration + community mapping)
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn calculate_modularity(&self, graph: &UndirectedGraph, communities: &[usize]) -> f64 {
        if graph.node_count() == 0 {
            return 0.0;
        }

        let mut total_weight = 0.0;
        let mut community_internal_weight = 0.0;
        let mut node_weights = vec![0.0; graph.node_count()];

        // Calculate total weight and node degrees
        for edge in graph.edge_references() {
            let weight = edge.weight();
            let source_idx = edge.source().0 as usize;
            let target_idx = edge.target().0 as usize;

            node_weights[source_idx] += weight;
            node_weights[target_idx] += weight;
            total_weight += weight * 2.0;

            // Check if edge is within same community
            if communities[source_idx] == communities[target_idx] {
                community_internal_weight += weight * 2.0;
            }
        }

        if total_weight == 0.0 {
            return 0.0;
        }

        // Calculate expected internal weight
        let mut expected_internal = 0.0;
        let mut community_degrees: HashMap<usize, f64> = HashMap::new();

        for (node_idx, &community) in communities.iter().enumerate() {
            *community_degrees.entry(community).or_insert(0.0) += node_weights[node_idx];
        }

        for degree in community_degrees.values() {
            expected_internal += degree * degree / total_weight;
        }

        // Modularity = (actual - expected) / total
        (community_internal_weight - expected_internal) / total_weight
    }
}

fn build_undirected_csr(graph: &UndirectedGraph) -> Option<trueno_graph::CsrGraph> {
    let mut csr = trueno_graph::CsrGraph::new();
    let mut has_edges = false;
    for edge in graph.edge_references() {
        let u = trueno_graph::NodeId(edge.source().0);
        let v = trueno_graph::NodeId(edge.target().0);
        let w = edge.weight() as f32;
        if csr.add_edge(u, v, w).is_ok() && csr.add_edge(v, u, w).is_ok() {
            has_edges = true;
        }
    }
    has_edges.then_some(csr)
}

fn canonicalize_louvain_assignments(
    n: usize,
    mut communities_vec: Vec<Vec<trueno_graph::NodeId>>,
) -> Vec<usize> {
    communities_vec.sort_by_key(|nodes| nodes.iter().map(|id| id.0).min().unwrap_or(u32::MAX));
    let mut assignments = vec![usize::MAX; n];
    let mut next_id = 0usize;
    for nodes in &communities_vec {
        let cid = next_id;
        next_id += 1;
        for &node_id in nodes {
            let idx = node_id.0 as usize;
            if idx < n {
                assignments[idx] = cid;
            }
        }
    }
    for slot in &mut assignments {
        if *slot == usize::MAX {
            *slot = next_id;
            next_id += 1;
        }
    }
    assignments
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    fn make_node_data() -> NodeData {
        NodeData {
            path: std::path::PathBuf::from("test.rs"),
            module: "test".to_string(),
            symbols: vec![],
            loc: 10,
            complexity: 1.0,
            ast_hash: 1,
        }
    }

    #[test]
    fn test_louvain_detector_default() {
        let detector = LouvainDetector::default();
        assert_eq!(detector.resolution, 1.0);
        assert_eq!(detector.max_iterations, 100);
    }

    #[test]
    fn test_louvain_detector_new() {
        let detector = LouvainDetector::new();
        assert_eq!(detector.resolution, 1.0);
    }

    #[test]
    fn test_louvain_detector_with_resolution() {
        let detector = LouvainDetector::new().with_resolution(0.5);
        assert_eq!(detector.resolution, 0.5);
    }

    #[test]
    fn test_detect_communities_empty_graph() {
        let mut detector = LouvainDetector::new();
        let graph = UndirectedGraph::default();
        let communities = detector.detect_communities(&graph);
        assert!(communities.is_empty());
    }

    #[test]
    fn test_detect_communities_single_node() {
        let mut detector = LouvainDetector::new();
        let mut graph = UndirectedGraph::default();
        graph.add_node(make_node_data());
        let communities = detector.detect_communities(&graph);
        assert_eq!(communities.len(), 1);
    }

    #[test]
    fn test_detect_communities_two_disconnected_nodes() {
        let mut detector = LouvainDetector::new();
        let mut graph = UndirectedGraph::default();
        graph.add_node(make_node_data());
        graph.add_node(make_node_data());
        let communities = detector.detect_communities(&graph);
        assert_eq!(communities.len(), 2);
    }

    #[test]
    fn test_detect_communities_two_connected_nodes() {
        let mut detector = LouvainDetector::new();
        let mut graph = UndirectedGraph::default();
        let n1 = graph.add_node(make_node_data());
        let n2 = graph.add_node(make_node_data());
        graph.add_edge(n1, n2, 1.0);
        let communities = detector.detect_communities(&graph);
        assert_eq!(communities.len(), 2);
        // Connected nodes should be in the same community
        assert_eq!(communities[0], communities[1]);
    }

    #[test]
    fn test_calculate_modularity_empty_graph() {
        let detector = LouvainDetector::new();
        let graph = UndirectedGraph::default();
        let communities: Vec<usize> = vec![];
        let modularity = detector.calculate_modularity(&graph, &communities);
        assert_eq!(modularity, 0.0);
    }

    #[test]
    fn test_calculate_modularity_single_community() {
        let detector = LouvainDetector::new();
        let mut graph = UndirectedGraph::default();
        let n1 = graph.add_node(make_node_data());
        let n2 = graph.add_node(make_node_data());
        graph.add_edge(n1, n2, 1.0);

        // All nodes in same community
        let communities = vec![0, 0];
        let modularity = detector.calculate_modularity(&graph, &communities);
        // With single community, modularity should be 0 or slightly positive
        assert!((-1.0..=1.0).contains(&modularity));
    }

    #[test]
    fn test_calculate_modularity_two_communities() {
        let detector = LouvainDetector::new();
        let mut graph = UndirectedGraph::default();
        let n1 = graph.add_node(make_node_data());
        let n2 = graph.add_node(make_node_data());
        let n3 = graph.add_node(make_node_data());
        let n4 = graph.add_node(make_node_data());

        // Two connected pairs
        graph.add_edge(n1, n2, 1.0);
        graph.add_edge(n3, n4, 1.0);

        // Two separate communities
        let communities = vec![0, 0, 1, 1];
        let modularity = detector.calculate_modularity(&graph, &communities);
        // With two perfect communities, modularity should be positive
        assert!(modularity > 0.0);
    }

    #[test]
    fn test_calculate_modularity_no_edges() {
        let detector = LouvainDetector::new();
        let mut graph = UndirectedGraph::default();
        graph.add_node(make_node_data());
        graph.add_node(make_node_data());

        let communities = vec![0, 1];
        let modularity = detector.calculate_modularity(&graph, &communities);
        assert_eq!(modularity, 0.0);
    }

    #[test]
    fn test_louvain_detector_clone() {
        let detector = LouvainDetector::new().with_resolution(0.75);
        let cloned = detector.clone();
        assert_eq!(cloned.resolution, 0.75);
        assert_eq!(cloned.max_iterations, 100);
    }

    #[test]
    fn test_louvain_detector_debug() {
        let detector = LouvainDetector::new();
        let debug_str = format!("{:?}", detector);
        assert!(debug_str.contains("LouvainDetector"));
        assert!(debug_str.contains("resolution"));
    }

    #[test]
    fn test_louvain_parity_with_trueno_graph() {
        // Two 3-node cliques joined by a single weak bridge edge.
        let mut graph = UndirectedGraph::default();
        let nodes: Vec<_> = (0..6).map(|_| graph.add_node(make_node_data())).collect();
        let edges = [
            (0usize, 1usize, 1.0f64),
            (1, 2, 1.0),
            (0, 2, 1.0),
            (3, 4, 1.0),
            (4, 5, 1.0),
            (3, 5, 1.0),
            (2, 3, 0.1),
        ];
        let mut csr = trueno_graph::CsrGraph::new();
        for &(u, v, w) in &edges {
            graph.add_edge(nodes[u], nodes[v], w);
            csr.add_edge(
                trueno_graph::NodeId(u as u32),
                trueno_graph::NodeId(v as u32),
                w as f32,
            )
            .expect("valid edge");
            csr.add_edge(
                trueno_graph::NodeId(v as u32),
                trueno_graph::NodeId(u as u32),
                w as f32,
            )
            .expect("valid reverse edge");
        }

        let mut detector = LouvainDetector::new();
        let run1 = detector.detect_communities(&graph);
        let run2 = detector.detect_communities(&graph);
        assert_eq!(run1, run2, "Louvain must be deterministic across runs");
        let pmat_mod = detector.calculate_modularity(&graph, &run1);

        let trueno_res = trueno_graph::louvain(&csr).expect("trueno_graph::louvain succeeds");
        assert!(
            trueno_res.num_communities >= 2,
            "expected >= 2 communities, got {}",
            trueno_res.num_communities
        );
        assert!(
            pmat_mod > 0.25 && trueno_res.modularity > 0.25,
            "expected positive modularity (>0.25): pmat={pmat_mod}, trueno={}",
            trueno_res.modularity
        );
    }
}
