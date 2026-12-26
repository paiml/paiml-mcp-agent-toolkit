#![cfg_attr(coverage_nightly, coverage(off))]
//! TDG visualization: terminal graph rendering via trueno-viz
//!
//! Uses force-directed layout with PageRank-based criticality scoring.
//! Supports multiple themes including colorblind-safe (Okabe-Ito palette).

use super::TdgCommandConfig;
use crate::services::agent_context::function_index::DefinitionType;
use crate::services::agent_context::{AgentContextIndex, FunctionEntry};
use crate::tdg::tdg_graph::TdgGraph;
use crate::tdg::TdgAnalyzer;
use anyhow::Result;
use std::path::Path;

/// The functions under `path`, linked by the calls that the function index finds, also between files.
/// Every function was linked with every later one of its file, called or not (GH-2719).
fn call_graph(path: &Path) -> Result<TdgGraph> {
    let index = AgentContextIndex::build(folder_of(path)).map_err(|e| anyhow::anyhow!(e))?;

    let mut graph = TdgGraph::new();
    let mut names = std::collections::HashMap::new();
    for (i, function) in index.all_functions().iter().enumerate() {
        let asked_for = !path.is_file() || path.file_name() == Some(function.file_path.as_ref());
        if !asked_for || function.definition_type != DefinitionType::Function {
            continue;
        }
        let name = free_name(&graph, function);
        if graph.add_function(name.clone()).is_ok() {
            names.insert(i, name);
        }
    }
    for (caller, name) in &names {
        let callees = index.calls_indices(*caller).unwrap_or_default();
        for callee in callees.iter().filter_map(|callee| names.get(callee)) {
            graph.add_edge(name, callee)?;
        }
    }
    Ok(graph)
}

/// `file::function`, with the line when that name is taken.
fn free_name(graph: &TdgGraph, function: &FunctionEntry) -> String {
    let name = format!("{}::{}", function.file_path, function.function_name);
    match graph.has_function(&name) {
        true => format!("{name}:{}", function.start_line),
        false => name,
    }
}

/// The folder of a file, or the folder itself. The parent of `lib.rs` is an empty path.
fn folder_of(path: &Path) -> &Path {
    let folder = match path.parent() {
        Some(parent) if path.is_file() => parent,
        _ => path,
    };
    match folder.as_os_str().is_empty() {
        true => Path::new("."),
        false => folder,
    }
}

/// Parse visualization theme from string
fn parse_viz_theme(theme_str: &str) -> crate::viz::terminal::TerminalTheme {
    use crate::viz::terminal::TerminalTheme;
    match theme_str.to_lowercase().as_str() {
        "high-contrast" | "highcontrast" => TerminalTheme::HighContrast,
        "light" => TerminalTheme::Light,
        "colorblind-safe" | "colorblind" | "cb" => TerminalTheme::ColorblindSafe,
        _ => TerminalTheme::Default,
    }
}

/// Print visualization legend and critical functions
fn print_viz_legend(
    tdg_graph: &crate::tdg::tdg_graph::TdgGraph,
    theme: crate::viz::terminal::TerminalTheme,
) {
    println!("\n--- TDG Dependency Graph ---");
    println!("Theme: {:?}", theme);
    println!("Nodes: {} functions", tdg_graph.num_nodes());
    println!("Edges: {} calls", tdg_graph.num_edges());

    let critical = tdg_graph.critical_functions();
    if !critical.is_empty() {
        println!("\nTop Critical Functions (by PageRank):");
        for (i, (name, score)) in critical.iter().take(10).enumerate() {
            println!("  {}. {} (score: {:.4})", i + 1, name, score);
        }
    }
}

/// Handle --viz mode: render TDG dependency graph in terminal
///
/// Uses trueno-viz force-directed layout with PageRank-based criticality scoring.
/// Supports multiple themes including colorblind-safe (Okabe-Ito palette).
pub(super) async fn handle_viz_mode(
    _analyzer: &TdgAnalyzer,
    config: &TdgCommandConfig,
) -> Result<()> {
    use crate::viz::terminal::{RenderConfig, Visualizable};

    let mut tdg_graph = call_graph(&config.path)?;
    tdg_graph.update_criticality()?;

    let theme = parse_viz_theme(&config.viz_theme);
    let render_config = RenderConfig {
        width: 120,
        height: 40,
        theme,
        mode: crate::viz::terminal::TerminalMode::AnsiTrueColor,
        iterations: 100,
        critical_threshold: 0.5,
        max_nodes: 50,
        show_labels: true,
    };

    println!("{}", tdg_graph.render_terminal(&render_config)?);
    print_viz_legend(&tdg_graph, theme);

    Ok(())
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tdg_viz_wave2_tests {
    use super::*;
    use crate::cli::TdgOutputFormat;
    use crate::viz::terminal::TerminalTheme;

    #[test]
    fn test_parse_viz_theme_variants() {
        assert!(matches!(
            parse_viz_theme("high-contrast"),
            TerminalTheme::HighContrast
        ));
        assert!(matches!(
            parse_viz_theme("highcontrast"),
            TerminalTheme::HighContrast
        ));
        assert!(matches!(parse_viz_theme("light"), TerminalTheme::Light));
        assert!(matches!(
            parse_viz_theme("colorblind"),
            TerminalTheme::ColorblindSafe
        ));
        assert!(matches!(
            parse_viz_theme("cb"),
            TerminalTheme::ColorblindSafe
        ));
        assert!(matches!(parse_viz_theme("unknown"), TerminalTheme::Default));
    }

    #[test]
    fn only_a_call_is_a_link() {
        let dir = tempfile::tempdir().expect("tempdir");
        let write = |name: &str, text: &str| {
            std::fs::write(dir.path().join(name), text).expect("write");
        };
        write(
            "a.rs",
            "pub fn alone() {}\npub fn other() {}\npub fn top() { helper() }\n",
        );
        write("b.rs", "pub fn helper() {}\npub struct Data;\n");

        let mut graph = call_graph(dir.path()).expect("graph");
        assert_eq!((graph.num_nodes(), graph.num_edges()), (4, 1));
        graph.update_criticality().expect("ranks");
        assert_eq!(graph.critical_functions()[0].0, "b.rs::helper");

        let graph = call_graph(&dir.path().join("a.rs")).expect("graph of one file");
        assert_eq!((graph.num_nodes(), graph.num_edges()), (3, 0));
    }

    #[tokio::test]
    async fn test_handle_viz_mode_renders_graph_for_tempdir() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("sample.rs"),
            "pub fn alpha() -> i32 { 1 }\npub fn beta() -> i32 { alpha() + 1 }\n",
        )
        .expect("write sample.rs");

        let analyzer = TdgAnalyzer::new().expect("analyzer");
        let config = TdgCommandConfig {
            path: dir.path().to_path_buf(),
            command: None,
            format: TdgOutputFormat::Table,
            config: None,
            quiet: true,
            include_components: false,
            min_grade: None,
            output: None,
            with_git_context: false,
            explain: false,
            threshold: 10,
            baseline: None,
            viz: true,
            viz_theme: "colorblind-safe".to_string(),
        };
        handle_viz_mode(&analyzer, &config)
            .await
            .expect("handle_viz_mode succeeds");
    }
}
