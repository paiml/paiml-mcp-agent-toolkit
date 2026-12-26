#![cfg_attr(coverage_nightly, coverage(off))]
// Semantic search commands - extracted for file health (CB-040)

use crate::cli::OutputFormat;
use clap::Subcommand;
use std::path::PathBuf;

/// Embed subcommands for semantic search
#[derive(Subcommand)]
#[cfg_attr(test, derive(Debug))]
#[command(after_help = "EXAMPLES:
# Sync embeddings for current codebase
pmat embed sync

# Check embedding database status
pmat embed status

# Clear all embeddings (requires confirmation)
pmat embed clear --confirm

# Sync with verbose output
pmat embed sync --verbose

# Check status in JSON format
pmat embed status --format json")]
/// Embed commands.
pub enum EmbedCommands {
    /// Sync embeddings for codebase
    Sync {
        /// Path to analyze
        #[arg(short, long, default_value = ".")]
        path: PathBuf,

        /// Index only files of this language: rust, typescript, python, c, cpp or go
        #[arg(long)]
        language: Option<String>,

        /// Output format
        #[arg(long, value_enum, default_value = "table")]
        format: OutputFormat,
    },

    /// Show embedding database status
    Status {
        /// Output format
        #[arg(long, value_enum, default_value = "table")]
        format: OutputFormat,
    },

    /// Clear all embeddings (requires --confirm)
    Clear {
        /// Confirm deletion
        #[arg(long)]
        confirm: bool,
    },
}

/// Semantic search subcommands
#[derive(Subcommand)]
#[cfg_attr(test, derive(Debug))]
pub enum SemanticCommands {
    /// Search code by natural language query
    Search {
        /// Natural language query
        query: String,

        /// Search mode
        #[arg(long = "search-mode", value_enum, default_value = "hybrid")]
        search_mode: SearchMode,

        /// Filter by language
        #[arg(long)]
        language: Option<String>,

        /// Max results to return
        #[arg(long, default_value_t = 10)]
        limit: usize,

        /// Output format
        #[arg(long, value_enum, default_value = "table")]
        format: OutputFormat,
    },

    /// Find code files similar to a reference file
    Similar {
        /// Reference file path
        file_path: PathBuf,

        /// Max results to return
        #[arg(long, default_value_t = 10)]
        limit: usize,

        /// Output format
        #[arg(long, value_enum, default_value = "table")]
        format: OutputFormat,
    },
}

/// Search mode for semantic search
#[derive(Clone, Debug, clap::ValueEnum, PartialEq)]
pub enum SearchMode {
    /// Keyword-only search (ripgrep)
    Keyword,
    /// Vector-only search (semantic similarity)
    Vector,
    /// Hybrid search (keyword + vector with RRF)
    Hybrid,
}

/// Clustering method for semantic analysis
#[derive(Clone, Debug, clap::ValueEnum, PartialEq)]
pub enum ClusterMethod {
    /// K-means clustering
    Kmeans,
    /// Hierarchical clustering
    Hierarchical,
    /// DBSCAN density-based clustering
    Dbscan,
}
