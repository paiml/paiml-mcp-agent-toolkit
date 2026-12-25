#![cfg_attr(coverage_nightly, coverage(off))]
//! Progress tracking for analysis operations
//!
//! This module provides progress bars and status tracking for long-running
//! analysis operations to improve user experience.
//!
//! NOTE: indicatif dependency removed to reduce transitive deps (saves 6 deps)
//! Using simple println-based progress reporting instead.
//!
//! ## Module structure
//!
//! - `progress_bar.rs`: SimpleProgressBar impl (Clone + methods)
//! - `progress_tracking.rs`: SimpleProgressStyle, ProgressTracker,
//!   FileClassificationReporter, SimpleMultiProgress impls
//! - `progress_tests.rs`: Unit tests and property tests

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// No-op progress bar that mimics indicatif::ProgressBar API
/// Used as a zero-dependency replacement for indicatif
pub struct SimpleProgressBar {
    message: Arc<Mutex<String>>,
    position: Arc<AtomicU64>,
    length: Arc<AtomicU64>,
    hidden: bool,
}

/// No-op progress style that mimics indicatif::ProgressStyle API
#[derive(Clone, Default)]
pub struct SimpleProgressStyle;

/// Progress tracker for analysis operations
#[derive(Clone)]
pub struct ProgressTracker {
    enable_progress: bool,
}

// Type aliases to ease transition from indicatif
pub type ProgressBar = SimpleProgressBar;
pub type ProgressStyle = SimpleProgressStyle;

// --- Submodule includes ---

include!("progress_bar.rs");
include!("progress_tracking.rs");
include!("progress_tests.rs");
