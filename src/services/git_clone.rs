#![cfg_attr(coverage_nightly, coverage(off))]
//! Git repository cloning and caching service
//!
//! This module provides efficient Git repository cloning with caching,
//! progress tracking, and automatic cleanup. It supports both HTTPS and SSH
//! URLs, handles authentication, and prevents redundant clones through
//! intelligent caching strategies.
//!
//! # Feature Flag
//!
//! This module requires the `git-lib` feature for full functionality.
//! Without it, only basic shell `git clone` is available.

#![cfg(feature = "git-lib")]

//! # Features
//!
//! - **URL Normalization**: Handles various GitHub URL formats
//! - **Smart Caching**: Avoids re-cloning already cached repositories
//! - **Progress Tracking**: Real-time clone progress reporting
//! - **Automatic Cleanup**: Removes old clones to save disk space
//! - **Concurrent Cloning**: Thread-safe operations with proper locking
//!
//! # Example
//!
//! ```no_run
//! use pmat::services::git_clone::{GitCloner, ClonedRepo};
//! use std::path::PathBuf;
//!
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! let cloner = GitCloner::new(PathBuf::from(".cache"));
//!
//! // Clone a repository
//! let result = cloner.clone_or_update("https://github.com/rust-lang/rust").await?;
//!
//! println!("Cloned to: {}", result.path.display());
//! println!("From cache: {}", result.cached);
//!
//! // Subsequent calls use cache
//! let cached = cloner.clone_or_update("https://github.com/rust-lang/rust").await?;
//! assert!(cached.cached);
//! # Ok(())
//! # }
//! ```

use anyhow::Result;

#[derive(Clone)]
/// Git cloner.
pub struct GitCloner {}

#[derive(Debug, Clone, PartialEq)]
/// Parsed git hub url.
pub struct ParsedGitHubUrl {
    pub owner: String,
    pub repo: String,
}

// --- Included implementation files ---

include!("git_clone_operations.rs");
include!("git_clone_url_parsing.rs");
