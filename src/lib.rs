//! # PMAT (Professional Project Quantitative Analysis Toolkit)
//!
//! A comprehensive toolkit for project analysis, quality assurance, and technical debt management.
//
// Coverage: Enable #[coverage(off)] attribute when cargo-llvm-cov instruments.
// Do not gate on `coverage_attr_stable` — cargo-llvm-cov 0.8.x sets both
// `coverage_nightly` and `coverage_attr_stable` even though the attribute is
// still gated on rustc nightly (E0658). See rust-lang/rust#84605.
#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
#![deny(unused_imports)]
#![deny(unused_variables)]
//
#![allow(clippy::needless_range_loop)]
#![allow(clippy::single_match)]
#![allow(clippy::ptr_arg)]
#![allow(clippy::only_used_in_recursion)]
#![allow(clippy::if_same_then_else)]
#![allow(clippy::arc_with_non_send_sync)]
#![allow(clippy::manual_clamp)]
// docs.rs: allow doc warnings that rustdoc treats as errors
#![allow(rustdoc::invalid_rust_codeblocks)]
#![allow(rustdoc::bare_urls)]
#![allow(rustdoc::broken_intra_doc_links)]
#![allow(rustdoc::invalid_html_tags)]
//! PMAT analyzes code quality, complexity and technical debt. It has a command line and an MCP
//! server, over stdio or HTTP.
//!
//! ## Core Modules
//!
//! ### Analysis Engines
//! - [`services::complexity`] - Code complexity analysis using AST parsing
//! - [`entropy`] - Actionable entropy analysis for pattern detection
//! - [`tdg`] - Technical Debt Grading system with persistent scoring
//! - [`wasm`] - WebAssembly quality assurance and verification
//!
//! ### Quality Assurance  
//! - [`qdd`] - Quality-Driven Development with automated code generation
//! - [`services`] - Core analysis services and quality gates
//! - [`models`] - Data models for analysis results and reports
//!
//! ### Interface Modules
//! - [`cli`] - Command-line interface
//! - [`mcp_pmcp`] - Model Context Protocol server, over stdio and HTTP
//! - `demo` - Demo server, only with the `demo` feature
//!
//! ### Infrastructure
//! - `agent` - Claude Code agent mode, only with the `agent-daemon` feature
//! - [`ast`] - Unified AST module for multi-language parsing
//! - [`contracts`] - Uniform contracts across ALL interfaces (CLI, MCP, HTTP)
//! - [`protocol`] - Unified protocol design per SPECIFICATION.md Section 3
//! - [`utils`] - Common utilities and helpers
//!
//! ## Quick Start Examples
//!
//! ### Basic Usage
//!
//! ```ignore
//! use pmat::{MetadataCache, ContentCache};
//! use std::sync::Arc;
//! use tokio::sync::RwLock;
//! use lru::LruCache;
//! use std::num::NonZeroUsize;
//!
//! // Create caches for template management
//! let metadata_cache: MetadataCache = Arc::new(RwLock::new(
//!     LruCache::new(NonZeroUsize::new(100).expect("internal error"))
//! ));
//! let content_cache: ContentCache = Arc::new(RwLock::new(
//!     LruCache::new(NonZeroUsize::new(50).expect("internal error"))  
//! ));
//!
//! // Caches are ready for use
//! assert!(metadata_cache.read().await.len() == 0);
//! assert!(content_cache.read().await.len() == 0);
//! ```
//!
//! ### Template Server Implementation
//!
//! ```ignore
//! use pmat::{TemplateServerTrait, S3Client};
//! use anyhow::Result;
//! use std::sync::Arc;
//!
//! // Example template server implementation
//! struct MyTemplateServer {
//!     client: S3Client,
//! }
//!
//! #[async_trait::async_trait]
//! impl TemplateServerTrait for MyTemplateServer {
//!     async fn get_template_metadata(&self, uri: &str) -> Result<Arc<pmat::PublicTemplateResource>> {
//!         // Implementation would fetch from storage
//!         # use pmat::PublicTemplateResource;
//!         # let resource = PublicTemplateResource::default();
//!         # Ok(Arc::new(resource))
//!         Ok(Arc::new(PublicTemplateResource::default()))
//!     }
//!
//!     async fn get_template_content(&self, s3_key: &str) -> Result<Arc<str>> {
//!         // Implementation would fetch content from S3
//!         Ok(Arc::from("template content"))
//!     }
//!
//!     async fn list_templates(&self, prefix: &str) -> Result<Vec<Arc<pmat::PublicTemplateResource>>> {
//!         // Implementation would list templates with prefix filter
//!         Ok(vec![])
//!     }
//!
//!     fn get_metadata_cache(&self) -> Option<&pmat::MetadataCache> {
//!         None // Optional caching
//!     }
//! }
//!
//! let server = MyTemplateServer { client: S3Client };
//! // Server is ready to handle template requests
//! ```

// Feature-gated: Experimental module (0% coverage, CLI-only usage via agent_handlers)
#[cfg(all(feature = "standard-deps", feature = "agent-daemon"))]
pub mod agent; // Claude Code Agent Mode implementation
               // Feature-gated: Actor system only used by mcp_integration (0% coverage, ~6,905 lines)
#[cfg(all(feature = "standard-deps", feature = "mcp-integration"))]
pub mod agents; // Agent system with Actix actors
#[cfg(feature = "standard-deps")]
pub mod ast; // Unified AST module for all language parsing
#[cfg(feature = "standard-deps")]
pub mod cli;
pub mod cli_exit;

/// Parity recording of an original program's behaviour (GH-1947).
#[cfg(feature = "standard-deps")]
pub mod parity;

/// Sovereign `pmat update` + daily check (pmat#1425).
pub mod self_update;

// Feature-gated: Demo/showcase functionality (opt-in, ~13,400 lines)
#[cfg(all(feature = "standard-deps", feature = "demo"))]
pub mod demo;
#[cfg(feature = "standard-deps")]
pub mod docs_enforcement; // Documentation quality enforcement (TICKET-PMAT-7001)
#[cfg(feature = "standard-deps")]
pub mod entropy; // Actionable entropy analysis
#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(feature = "standard-deps")]
pub mod explain; // Check/metric explanation registry (--explain)
#[cfg(feature = "standard-deps")]
pub mod graph; // Graph-theoretic analysis for dependency networks
#[cfg(feature = "standard-deps")]
#[cfg(feature = "standard-deps")]
pub mod mcp; // MCP tools and handlers (Sprint 30: Semantic search tools)
             // Feature-gated: Experimental module (0% coverage, not production-ready)
#[cfg(all(feature = "standard-deps", feature = "mcp-integration"))]
pub mod mcp_integration; // MCP protocol integration
#[cfg(feature = "standard-deps")]
pub mod mcp_pmcp; // Now always available with pmcp 1.0
#[cfg(feature = "standard-deps")]
pub mod models;
// Feature-gated: Only used by agents and mcp_integration modules (~921 lines)
#[cfg(all(feature = "standard-deps", feature = "mcp-integration"))]
pub mod modules; // Modular monolith architecture
#[cfg(feature = "standard-deps")]
pub mod prompts; // AI prompt generation from organizational intelligence (Phase 4)
#[cfg(feature = "standard-deps")]
pub mod qdd; // Quality-Driven Development tool
#[cfg(feature = "standard-deps")]
pub mod quality; // Quality gates and enforcement (Sprint 18: Gate executor)
#[cfg(feature = "standard-deps")]
pub mod red_team; // Automated hallucination detection (EXTREME TDD - Sprint 47)
#[cfg(feature = "standard-deps")]
pub mod roadmap; // Roadmap-driven development with quality gates
#[cfg(feature = "standard-deps")]
pub mod scaffold;
#[cfg(feature = "standard-deps")]
pub mod services;
#[cfg(feature = "standard-deps")]
pub mod stateless_server;
#[cfg(feature = "standard-deps")]
pub mod tdg; // Technical Debt Grading system
#[cfg(feature = "standard-deps")]
pub mod test_performance;
// Feature-gated: Workflow orchestration only used by mcp_integration (0% coverage, ~5,608 lines)
#[cfg(feature = "standard-deps")]
pub mod unified_quality; // Unified Quality Enforcement System
#[cfg(feature = "standard-deps")]
pub mod utils;
#[cfg(all(feature = "standard-deps", feature = "mcp-integration"))]
pub mod workflow; // Workflow orchestration engine
#[cfg(feature = "standard-deps")]
pub use utils::yaml;
#[cfg(feature = "standard-deps")]
pub mod viz; // Terminal graph visualization (trueno-viz integration)
#[cfg(all(feature = "standard-deps", feature = "wasm-ast"))]
pub mod wasm; // WebAssembly quality assurance module

#[cfg(feature = "standard-deps")]
use anyhow::Result;
#[cfg(feature = "standard-deps")]
use std::sync::Arc;

#[cfg(feature = "standard-deps")]
use crate::models::template::TemplateResource;
#[cfg(feature = "standard-deps")]
use crate::services::renderer::TemplateRenderer;

// Re-exports for test compatibility
#[cfg(feature = "standard-deps")]
pub use crate::models::template::TemplateResource as PublicTemplateResource;
#[cfg(feature = "standard-deps")]
pub use crate::services::renderer::TemplateRenderer as PublicTemplateRenderer;

/// Template server trait defining the interface for template management operations.
///
/// This trait provides methods for retrieving template metadata and content,
/// as well as access to caching and rendering capabilities. Implementations
/// can use different storage backends (S3, local filesystem, etc.).
///
/// # Examples
///
/// ```ignore
/// use pmat::{TemplateServerTrait, TemplateRenderer, S3Client, MetadataCache, ContentCache};
/// use anyhow::Result;
/// use std::sync::Arc;
///
/// struct ExampleTemplateServer {
///     renderer: TemplateRenderer,
/// }
///
/// #[async_trait::async_trait]
/// impl TemplateServerTrait for ExampleTemplateServer {
///     async fn get_template_metadata(&self, uri: &str) -> Result<Arc<pmat::PublicTemplateResource>> {
///         // Fetch metadata from storage based on URI
///         Ok(Arc::new(pmat::PublicTemplateResource::default()))
///     }
///
///     async fn get_template_content(&self, s3_key: &str) -> Result<Arc<str>> {
///         // Fetch template content from storage
///         Ok(Arc::from("template content"))
///     }
///
///     async fn list_templates(&self, prefix: &str) -> Result<Vec<Arc<pmat::PublicTemplateResource>>> {
///         // List templates with optional prefix filter
///         Ok(vec![])
///     }
///
///     fn get_renderer(&self) -> &TemplateRenderer {
///         &self.renderer
///     }
///
///     fn get_metadata_cache(&self) -> Option<&MetadataCache> {
///         None // No caching in this example
///     }
///
///     fn get_content_cache(&self) -> Option<&ContentCache> {
///         None
///     }
///
///     fn get_s3_client(&self) -> Option<&S3Client> {
///         None
///     }
///
///     fn get_bucket_name(&self) -> Option<&str> {
///         None
///     }
/// }
/// ```
#[cfg(feature = "standard-deps")]
#[async_trait::async_trait]
pub trait TemplateServerTrait: Send + Sync {
    /// Retrieves template metadata for the given URI.
    ///
    /// # Arguments
    /// * `uri` - The URI identifying the template
    ///
    /// # Returns
    /// Template resource containing metadata information
    async fn get_template_metadata(&self, uri: &str) -> Result<Arc<TemplateResource>>;

    /// Retrieves template content from storage.
    ///
    /// # Arguments  
    /// * `s3_key` - The storage key for the template content
    ///
    /// # Returns
    /// Template content as a shared string reference
    async fn get_template_content(&self, s3_key: &str) -> Result<Arc<str>>;

    /// Lists templates with optional prefix filtering.
    ///
    /// # Arguments
    /// * `prefix` - Optional prefix to filter template names
    ///
    /// # Returns
    /// Vector of template resources matching the prefix
    async fn list_templates(&self, prefix: &str) -> Result<Vec<Arc<TemplateResource>>>;

    /// Gets the template renderer instance.
    fn get_renderer(&self) -> &TemplateRenderer;
}

// Public exports for CLI consumption
#[cfg(feature = "standard-deps")]
pub use models::error::TemplateError;
#[cfg(feature = "standard-deps")]
pub use models::template::{ParameterSpec, ParameterType};
#[cfg(feature = "standard-deps")]
pub use services::template_service::{
    generate_template, list_templates, scaffold_project, search_templates, validate_template,
};

// #696: `pub async fn run_mcp_server<T: TemplateServerTrait>(…)` used to live
// here, together with its private helper chain (`should_skip_line`,
// `process_mcp_line`, `parse_mcp_request`, `handle_valid_request`,
// `handle_parse_error`, `write_response_to_stdout`). It was a SECOND MCP stdio
// server, reachable from the library API and kept alive by its own tests, and
// it did not serve what `pmat` serves: 21 tools against the live server's 20,
// only 7 names in common, those 7 taking different arguments
// (`project_path` string vs `paths` array), and 7 of the 21 describing
// themselves as "(unimplemented stub — KAIZEN-0200)" and answering -32001.
// An advertised path that reaches a different server is the defect, so it is
// deleted rather than re-pointed.
//
// The one MCP stdio entry point is `crate::mcp_pmcp::run_stdio_server`, which
// `src/bin/pmat.rs` and `cli::run` both call. `mcp_pmcp`'s
// `lib_rs_exposes_no_second_mcp_stdio_server` test fails if this file grows
// another one.

// Tests previously included via #[path = "../tests/..."] are now compiled
// only through tests/all.rs to avoid "file loaded as module multiple times"
// errors in Rust 1.94+. See paiml-mcp-agent-toolkit#282.

/// What a refused call says, or nothing when it was not refused.
#[cfg(test)]
pub(crate) fn error_of<T, E: std::fmt::Display>(result: Result<T, E>) -> String {
    result
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default()
}

// #976: `cargo test` never compiles `build.rs`, so the build script's logic is
// unreachable from every test target. Its testable core lives in
// `build_support.rs` at the crate root, which `build.rs` pulls in with
// `include!`; compiling the same file here under `cfg(test)` is what lets
// `cargo test --lib` run its regression tests. Test-only: this adds nothing to
// the shipped library.
#[cfg(test)]
#[allow(dead_code, clippy::unwrap_used, clippy::expect_used)]
#[path = "../build_support.rs"]
mod build_support;

// PMAT-630 (#1034 EV-4): the mutation-on-diff gate is a shell script, for the
// same reason `build_support` is compiled here — the thing CI runs has to be the
// thing that is tested. Registering the module in `lib.rs` rather than adding a
// file under `tests/` is not a style choice: `autotests = false`
// (`Cargo.toml:30`) means an unregistered test file is silently never compiled,
// and a mutation gate whose own tests do not run would be the joke it exists to
// prevent. `cargo test --lib -- mutation_diff_gate` lists them.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod mutation_diff_gate_tests;

// #1023: no code hides behind a cfg that no build sets. Registered here for the same reason
// as the two modules above: `autotests = false`. `cargo test --lib -- quarantine` runs it.
#[cfg(test)]
mod broken_tests_quarantine_tests;

// #1075: the lockfile dependency policy that keeps thrift (GHSA-2f9f-gq7v-9h6m)
// out and the aprender/arrow stack at one version. Registered here for the same
// reason as the three modules above — `autotests = false`, so an unregistered
// test file is silently never compiled, and a supply-chain assertion that never
// runs reads as a guarantee while providing none.
// `cargo test --lib -- dependency_policy`.
#[cfg(test)]
mod dependency_policy_tests;

// #1528: EMR-1 read-only verifier (`scripts/emr1-verify.sh`). Registered here for the same
// reason as the modules above: `autotests = false` means an unregistered test file never
// compiles. `cargo test --lib -- emr1_verify`.
#[cfg(test)]
mod emr1_verify_tests;

// PMAT-1365: `make gate` is declared, and its table cannot quietly stop covering the
// required status checks. Registered here for the same reason as the modules above —
// `autotests = false`, so an unregistered test file is silently never compiled, and the
// one half of the gate's falsifier that `ci / gate` reaches would reach nothing. Gated on
// `standard-deps` because it reads the workflows with serde_yaml_ng.
// `cargo test --lib -- make_gate_tests`.
#[cfg(all(test, feature = "standard-deps"))]
mod make_gate_tests;

// RUSTSEC-2026-0543 (chrono unmaintained): the one dated ignore row in deny.toml and
// .cargo/audit.toml is bounded by these checks (#1814). A lib-test module, not a file under
// `tests/`: the required CI job runs `cargo test --lib` and nothing else, so an integration
// target would never run. `cargo test --lib -- chrono_advisory_bounds_tests`.
#[cfg(test)]
mod chrono_advisory_bounds_tests;

#[cfg(test)]
pub(crate) mod test_support;
