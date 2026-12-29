#![cfg_attr(coverage_nightly, coverage(off))]
// Roadmap commands and server transport enums - extracted for file health (CB-040)

use crate::cli::OutputFormat;
use clap::Subcommand;
use std::path::PathBuf;

/// Roadmap management subcommands
#[derive(Subcommand)]
#[cfg_attr(test, derive(Debug))]
pub enum RoadmapCommands {
    /// The ONE writer of docs/roadmaps/roadmap.yaml (#1370). When
    /// docs/roadmaps/entries/ exists, regenerate roadmap.yaml from its base and the
    /// per-ticket fragments `pmat work add` writes — deterministic, under the
    /// roadmap lock; run it on the default branch, never in a pull request.
    /// Otherwise render a canonical ROADMAP.yaml (MACS F6 / Component 32): ids
    /// sorted, generation timestamp excluded from the content hash.
    /// Exit: 0 ok, 1 drift (--check), 2 an input that cannot be read.
    Sync {
        /// Optional pinned GitHub export sha to fold into the content hash
        #[arg(long)]
        gh_snapshot: Option<String>,

        /// Print the render to stdout instead of writing it
        #[arg(long)]
        dry_run: bool,

        /// Write nothing; exit 1 when what is on disk is not the render (naming the
        /// first differing row), 2 when an input cannot be read. The parity gate.
        #[arg(long, conflicts_with = "dry_run")]
        check: bool,

        /// Project path (default: current directory)
        #[arg(short = 'p', long = "path", default_value = ".")]
        path: PathBuf,
    },

    /// Regenerate docs/roadmaps/roadmap.yaml from its base and docs/roadmaps/entries/<id>.yaml
    /// (PMAT-1363). A fragment supersedes the base row with its id and lands at its
    /// sorted slot. Idempotent and deterministic. Prints the aggregate by default.
    /// Exit: 0 ok, 1 a violation, 2 an input that cannot be read.
    Aggregate {
        /// Write the aggregate back to the roadmap (under the repository's roadmap lock)
        #[arg(long, conflicts_with = "check")]
        write: bool,

        /// Exit 1, naming the first differing row, when the roadmap is not what the
        /// aggregator produces, or when re-aggregating would change it
        #[arg(long)]
        check: bool,

        /// The roadmap to aggregate
        #[arg(long, default_value = "docs/roadmaps/roadmap.yaml")]
        roadmap: PathBuf,

        /// Read fragments from here instead of `entries/` beside --roadmap
        #[arg(long)]
        entries: Option<PathBuf>,
    },

    /// Initialize a new sprint in the roadmap
    Init {
        /// Sprint version (e.g., v2.6.0)
        #[arg(long)]
        version: String,

        /// Sprint title
        #[arg(long)]
        title: String,

        /// Sprint duration in days
        #[arg(long, default_value = "14")]
        duration_days: u32,

        /// Sprint priority (P0, P1, P2)
        #[arg(long, default_value = "P0")]
        priority: String,
    },

    /// Generate PDMT todos from roadmap tasks
    Todos {
        /// Sprint ID to generate todos for (uses current if not specified)
        #[arg(long)]
        sprint: Option<String>,

        /// Output file path for todos
        #[arg(long, default_value = "todos.md")]
        output: PathBuf,

        /// Include quality gate requirements in todos
        #[arg(long)]
        include_quality_gates: bool,
    },

    /// Start working on a task
    Start {
        /// Task ID (e.g., PMAT-3001)
        task_id: String,

        /// Create a git branch for the task
        #[arg(long)]
        create_branch: bool,
    },

    /// Complete a task (with quality validation)
    Complete {
        /// Task ID (e.g., PMAT-3001)
        task_id: String,

        /// Skip quality gate checks
        #[arg(long)]
        skip_quality_check: bool,
    },

    /// Check sprint or task status
    Status {
        /// Sprint ID to check
        #[arg(long)]
        sprint: Option<String>,

        /// Task ID to check
        #[arg(long)]
        task: Option<String>,

        /// Output format
        #[arg(long, value_enum, default_value = "table")]
        format: OutputFormat,
    },

    /// Validate sprint readiness for release
    Validate {
        /// Sprint ID to validate
        #[arg(long)]
        sprint: String,

        /// Fail if validation fails (exit code 1)
        #[arg(long)]
        strict: bool,
    },

    /// Run quality checks for a task
    QualityCheck {
        /// Task ID to check
        #[arg(long)]
        task_id: String,
    },
}

/// Test suite types for performance validation
#[derive(Clone, Debug, clap::ValueEnum, PartialEq)]
pub enum TestSuite {
    /// Performance tests per SPECIFICATION.md Section 30
    Performance,
    /// Property-based testing expansion per SPECIFICATION.md Section 28
    Property,
    /// Integration test suite
    Integration,
    /// Regression detection tests
    Regression,
    /// Memory usage validation tests
    Memory,
    /// Throughput validation tests
    Throughput,
    /// All test suites
    All,
}

/// Transport protocol options for serve command
#[derive(Clone, Debug, clap::ValueEnum)]
#[cfg_attr(test, derive(PartialEq))]
pub enum ServeTransport {
    /// Streamable-HTTP MCP endpoint at the ROOT path. THE ONLY ONE IMPLEMENTED
    Http,
    /// NOT IMPLEMENTED — exits 2
    WebSocket,
    /// NOT IMPLEMENTED — exits 2
    HttpSse,
    /// NOT IMPLEMENTED — exits 2
    Both,
    /// NOT IMPLEMENTED — exits 2
    All,
}
