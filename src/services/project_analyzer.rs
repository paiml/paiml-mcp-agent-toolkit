#![cfg_attr(coverage_nightly, coverage(off))]
//! Project analyzer for codebase exploration and dependency analysis
//!
//! This module provides the core project analysis functionality, serving as
//! the entry point for analyzing codebases. It coordinates file discovery,
//! source file identification, and dependency graph construction to provide
//! a comprehensive view of project structure.
//!
//! # Features
//!
//! - **Automatic File Discovery**: Finds all relevant source files in a project
//! - **Language Detection**: Identifies programming languages by file extension
//! - **Dependency Graph Building**: Constructs relationships between code elements
//! - **Gitignore Respect**: Automatically excludes ignored files
//! - **Cross-language Support**: Handles mixed-language projects
//!
//! # Supported Languages
//!
//! - Rust (.rs)
//! - Python (.py)
//! - JavaScript/TypeScript (.js, .ts, .jsx, .tsx)
//! - Java (.java)
//! - Kotlin (.kt)
//! - C/C++ (.c, .cpp, .h, .hpp)
//!
//! # Example
//!
//! ```no_run
//! use pmat::services::project_analyzer::Project;
//! use std::path::Path;
//!
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! let project = Project::new(Path::new("./src"))?;
//!
//! // Get all source files in the project
//! let source_files = project.source_files();
//! println!("Found {} source files", source_files.len());
//!
//! // Build dependency graph for analysis
//! let dependency_graph = project.build_dependency_graph().await?;
//! println!("Graph has {} nodes and {} edges",
//!          dependency_graph.nodes.len(),
//!          dependency_graph.edges.len());
//!
//! // Analyze specific aspects
//! for file in source_files.iter().take(5) {
//!     println!("  - {}", file.display());
//! }
//! # Ok(())
//! # }
//! ```

use crate::services::file_discovery::ProjectFileDiscovery;
use anyhow::Result;
use std::path::{Path, PathBuf};

/// Represents a project for analysis
pub struct Project {
    root: PathBuf,
    file_discovery: ProjectFileDiscovery,
}

impl Project {
    /// Create a new project instance
    ///
    /// # Examples
    ///
    /// ```rust
    /// use pmat::services::project_analyzer::Project;
    /// use std::path::Path;
    ///
    /// let project = Project::new(Path::new(".")).unwrap();
    /// assert_eq!(project.root(), Path::new("."));
    /// ```
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn new(root: &Path) -> Result<Self> {
        Ok(Self {
            root: root.to_path_buf(),
            file_discovery: ProjectFileDiscovery::new(root.to_path_buf()),
        })
    }

    /// Get all source files in the project
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "path_exists")]
    pub fn source_files(&self) -> Vec<PathBuf> {
        self.file_discovery
            .discover_files()
            .unwrap_or_default()
            .into_iter()
            .filter(|f| self.is_source_file(f))
            .collect()
    }

    /// Check if a file is a source file
    fn is_source_file(&self, path: &Path) -> bool {
        if let Some(ext) = path.extension() {
            matches!(
                ext.to_str().unwrap_or(""),
                "rs" | "py"
                    | "js"
                    | "ts"
                    | "tsx"
                    | "jsx"
                    | "java"
                    | "kt"
                    | "cpp"
                    | "c"
                    | "h"
                    | "hpp"
            )
        } else {
            false
        }
    }
}
