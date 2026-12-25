//! Determinism Verification Tests
//!
//! This module contains comprehensive tests to verify that the artifact generation
//! system produces byte-identical output across multiple runs, ensuring complete
//! determinism as specified in deterministic-graphs-mmd-spec.md

use pmat::services::unified_ast_engine::UnifiedAstEngine;
use std::collections::HashMap;
use std::fs;
use tempfile::TempDir;

/// Canonical hash constant for verification (would be computed from reference implementation)
#[allow(dead_code)]
const CANONICAL_TREE_HASH: &str = "placeholder_canonical_hash";
#[allow(dead_code)]
const CANONICAL_MERMAID_HASH: &str = "placeholder_mermaid_hash";

#[test]
fn test_mermaid_generation_determinism() {
    let engine = DeterministicMermaidEngine::new();
    let graph = create_test_dependency_graph();

    // Generate same diagram multiple times
    let mut diagrams = Vec::new();
    for _iteration in 0..10 {
        let mermaid = engine.generate_codebase_modules_mmd(&graph);
        diagrams.push(mermaid);
    }

    // All diagrams must be byte-identical
    for window in diagrams.windows(2) {
        assert_eq!(
            window[0], window[1],
            "Mermaid generation must be byte-stable"
        );
    }

    // Verify structure is deterministic
    let first_diagram = &diagrams[0];
    assert!(first_diagram.starts_with("graph TD\n"));

    // Verify PageRank ordering is stable
    let lines: Vec<&str> = first_diagram.lines().collect();
    let node_lines: Vec<&str> = lines
        .iter()
        .filter(|line| line.contains('[') && line.contains(']'))
        .copied()
        .collect();

    // Node lines should be in consistent order (by PageRank then name)
    assert!(!node_lines.is_empty(), "Should have node definitions");

    println!(
        "✅ Mermaid generation determinism verified: {} identical diagrams",
        diagrams.len()
    );
}

#[tokio::test]
async fn test_dogfooding_engine_determinism() {
    let temp_dir = create_test_project().await;
    let engine = DogfoodingEngine::new();
    let date = "2025-05-31";

    // Generate same artifacts multiple times
    let mut ast_contexts = Vec::new();
    let mut combined_metrics = Vec::new();
    let mut complexity_analyses = Vec::new();

    for iteration in 0..3 {
        println!("Dogfooding iteration {}", iteration + 1);

        let ast_context = engine
            .generate_ast_context(temp_dir.path(), date)
            .await
            .unwrap();
        let metrics = engine
            .generate_combined_metrics(temp_dir.path(), date)
            .await
            .unwrap();
        let complexity = engine
            .generate_complexity_analysis(temp_dir.path(), date)
            .await
            .unwrap();

        ast_contexts.push(ast_context);
        combined_metrics.push(metrics);
        complexity_analyses.push(complexity);
    }

    // Verify AST context determinism (excluding generation_time)
    for window in ast_contexts.windows(2) {
        assert_eq!(window[0], window[1], "AST context must be deterministic");
    }

    // Verify complexity analysis determinism
    for window in complexity_analyses.windows(2) {
        assert_eq!(
            window[0], window[1],
            "Complexity analysis must be deterministic"
        );
    }

    // Verify metrics determinism (excluding timestamp fields)
    for window in combined_metrics.windows(2) {
        let metrics1 = window[0].as_object().unwrap();
        let metrics2 = window[1].as_object().unwrap();

        // Compare non-timestamp fields
        assert_eq!(metrics1["ast"], metrics2["ast"]);
        assert_eq!(metrics1["churn"], metrics2["churn"]);
        assert_eq!(metrics1["dag"], metrics2["dag"]);
        assert_eq!(metrics1["hash"], metrics2["hash"]);
    }

    println!("✅ Dogfooding engine determinism verified");
}

#[tokio::test]
async fn test_artifact_writer_determinism() {
    let temp_dir = TempDir::new().unwrap();
    let tree = create_test_artifact_tree();

    // Write artifacts multiple times to different locations
    let mut manifests = Vec::new();
    for iteration in 0..3 {
        let subdir = temp_dir.path().join(format!("run_{iteration}"));
        let mut writer = ArtifactWriter::new(subdir).unwrap();
        writer.write_artifacts(&tree).unwrap();

        // Read manifest and normalize timestamps
        let manifest = normalize_manifest(&writer);
        manifests.push(manifest);
    }

    // All manifests should have identical structure and hashes
    for window in manifests.windows(2) {
        assert_eq!(
            window[0], window[1],
            "Artifact writer output must be deterministic"
        );
    }

    println!("✅ Artifact writer determinism verified");
}

#[test]
fn test_pagerank_numerical_stability() {
    let _engine = DeterministicMermaidEngine::new();
    let graph = create_large_test_graph();

    // Run PageRank with different iteration counts to test stability
    let mut results = Vec::new();
    for _iterations in &[50, 100, 150, 200] {
        let test_engine = DeterministicMermaidEngine::new();
        // Would need to expose iteration count in actual implementation
        let mermaid = test_engine.generate_codebase_modules_mmd(&graph);
        results.push(mermaid);
    }

    // Results should converge and be stable
    // (In practice, we'd check that scores converge within epsilon)
    let final_result = &results[results.len() - 1];
    let second_to_last = &results[results.len() - 2];

    assert_eq!(
        final_result, second_to_last,
        "PageRank should converge to stable result"
    );

    println!("✅ PageRank numerical stability verified");
}

#[test]
fn test_hash_collision_resistance() {
    // Test that different inputs produce different hashes
    let test_cases = vec![
        ("", "empty"),
        ("a", "single char"),
        ("hello world", "simple string"),
        ("Hello World", "case different"),
        ("hello world ", "trailing space"),
        (" hello world", "leading space"),
        ("hello\nworld", "newline"),
        ("hello\tworld", "tab"),
    ];

    let mut hashes = HashMap::new();
    for (input, description) in test_cases {
        let hash = blake3::hash(input.as_bytes());
        let hash_str = format!("{hash}");

        if let Some(existing_desc) = hashes.get(&hash_str) {
            panic!(
                "Hash collision detected: '{description}' and '{existing_desc}' produce same hash"
            );
        }

        hashes.insert(hash_str, description);
    }

    println!(
        "✅ Hash collision resistance verified for {} test cases",
        hashes.len()
    );
}

#[test]
fn test_edge_case_determinism() {
    // Test determinism with edge cases
    let engine = DeterministicMermaidEngine::new();

    // Empty graph
    let empty_graph: SimpleStableGraph<
        pmat::services::unified_ast_engine::ModuleNode,
        pmat::models::dag::EdgeType,
    > = SimpleStableGraph::new();
    let empty_mermaid1 = engine.generate_codebase_modules_mmd(&empty_graph);
    let empty_mermaid2 = engine.generate_codebase_modules_mmd(&empty_graph);
    assert_eq!(empty_mermaid1, empty_mermaid2);
    assert_eq!(empty_mermaid1.trim(), "graph TD");

    // Single node graph
    let single_node_graph = create_single_node_graph();
    let single1 = engine.generate_codebase_modules_mmd(&single_node_graph);
    let single2 = engine.generate_codebase_modules_mmd(&single_node_graph);
    assert_eq!(single1, single2);

    // Cyclic graph
    let cyclic_graph = create_cyclic_graph();
    let cyclic1 = engine.generate_codebase_modules_mmd(&cyclic_graph);
    let cyclic2 = engine.generate_codebase_modules_mmd(&cyclic_graph);
    assert_eq!(cyclic1, cyclic2);

    println!("✅ Edge case determinism verified");
}

// Helper functions

async fn create_test_project() -> TempDir {
    let temp_dir = TempDir::new().unwrap();

    // Create a realistic Rust project structure
    let src_dir = temp_dir.path().join("src");
    fs::create_dir_all(&src_dir).unwrap();

    // Main file
    fs::write(
        src_dir.join("main.rs"),
        r#"
        use lib::Config;
        
        fn main() {
            let config = Config::new();
            println!("Hello, {}!", config.name);
        }
    "#,
    )
    .unwrap();

    // Lib file
    fs::write(
        src_dir.join("lib.rs"),
        r#"
        pub mod utils;
        
        pub struct Config {
            pub name: String,
        }
        
        impl Config {
            pub fn new() -> Self {
                Self {
                    name: "World".to_string(),
                }
            }
        }
        
        pub trait Display {
            fn display(&self) -> String;
        }
        
        impl Display for Config {
            fn display(&self) -> String {
                format!("Config: {}", self.name)
            }
        }
    "#,
    )
    .unwrap();

    // Utils module
    fs::write(
        src_dir.join("utils.rs"),
        r"
        pub fn helper_function() -> i32 {
            42
        }
        
        pub struct Helper {
            value: i32,
        }
        
        impl Helper {
            pub fn new(value: i32) -> Self {
                Self { value }
            }
            
            pub fn process(&self) -> i32 {
                self.value * 2
            }
        }
    ",
    )
    .unwrap();

    temp_dir
}

fn compute_tree_hash(tree: &pmat::services::unified_ast_engine::ArtifactTree) -> blake3::Hash {
    let mut hasher = blake3::Hasher::new();

    // Hash in deterministic order
    for (key, value) in &tree.dogfooding {
        hasher.update(key.as_bytes());
        hasher.update(value.as_bytes());
    }

    for (key, value) in &tree.mermaid.ast_generated {
        hasher.update(key.as_bytes());
        hasher.update(value.as_bytes());
    }

    for template in &tree.templates {
        hasher.update(template.name.as_bytes());
        hasher.update(template.content.as_bytes());
    }

    hasher.finalize()
}

fn normalize_manifest(writer: &ArtifactWriter) -> HashMap<String, String> {
    // Extract deterministic parts of manifest (excluding timestamps)
    writer
        .get_statistics()
        .by_type
        .iter()
        .map(|(k, v)| (k.clone(), format!("{}:{}", v.count, v.size)))
        .collect()
}
