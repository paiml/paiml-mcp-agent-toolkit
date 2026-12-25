#![cfg_attr(coverage_nightly, coverage(off))]
//! File classification and filtering for code analysis.
//!
//! This module provides intelligent file classification to determine which files
//! should be analyzed, skipped, or specially handled. It detects vendor code,
//! build artifacts, generated files, and minified content to ensure analysis
//! focuses on human-written source code.
//!
//! # Classification Rules
//!
//! - **Vendor Detection**: Identifies third-party dependencies and libraries
//! - **Build Artifacts**: Skips compiled output and build directories
//! - **Minified Files**: Detects compressed/minified code via entropy analysis
//! - **Large Files**: Handles files exceeding size thresholds
//! - **Binary Detection**: Identifies non-text files
//!
//! # Example
//!
//! ```ignore
//! use pmat::services::file_classifier::{FileClassifier, FileClassifierConfig};
//! use std::path::Path;
//!
//! let config = FileClassifierConfig {
//!     skip_vendor: true,
//!     max_line_length: 10_000,
//!     max_file_size: 1_048_576,
//! };
//!
//! let classifier = FileClassifier::from_config(&config);
//!
//! // Check if a file should be analyzed
//! let path = Path::new("src/main.rs");
//! match classifier.classify(path) {
//!     pmat::services::file_classifier::FileDecision::Parse => {
//!         println!("File should be analyzed");
//!     }
//!     pmat::services::file_classifier::FileDecision::Skip(reason) => {
//!         println!("Skipping file: {:?}", reason);
//!     }
//! }
//! ```ignore

use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
/// Configuration for file classifier.
pub struct FileClassifierConfig {
    pub skip_vendor: bool,
    pub max_line_length: usize,
    pub max_file_size: usize,
}

/// Maximum line length before considering a file unparseable
const DEFAULT_MAX_LINE_LENGTH: usize = 10_000;

/// Maximum file size for AST parsing (1MB)
pub const DEFAULT_MAX_FILE_SIZE: usize = 1_048_576;

// ---------------------------------------------------------------------------
// Static patterns (deterministic ordering)
// ---------------------------------------------------------------------------

/// Deterministic vendor detection rules
static VENDOR_RULES: LazyLock<VendorRules> = LazyLock::new(|| VendorRules {
    // Deterministic ordering for consistent results
    path_patterns: vec![
        "vendor/",
        "node_modules/",
        "third_party/",
        "external/",
        ".yarn/",
        "bower_components/",
        ".min.",
        ".bundle.",
    ],
    file_patterns: vec![
        r"\.min\.(js|css)$",
        r"\.bundle\.js$",
        r"-min\.js$",
        r"\.packed\.js$",
        r"\.dist\.js$",
        r"\.production\.js$",
    ],
    // Content signatures (first 256 bytes)
    content_signatures: vec![
        b"/*! jQuery" as &[u8],
        b"/*! * Bootstrap" as &[u8],
        b"!function(e,t){" as &[u8], // Common minification pattern
        b"/*! For license information" as &[u8],
        b"/** @license React" as &[u8],
    ],
});

// ---------------------------------------------------------------------------
// Core types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
/// File classifier.
pub struct FileClassifier {
    pub max_line_length: usize,
    pub max_file_size: usize,
    pub vendor_patterns: Vec<String>,
    pub skip_vendor: bool,
}

impl Default for FileClassifier {
    fn default() -> Self {
        Self {
            max_line_length: DEFAULT_MAX_LINE_LENGTH,
            max_file_size: DEFAULT_MAX_FILE_SIZE,
            vendor_patterns: VENDOR_RULES
                .path_patterns
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            skip_vendor: true,
        }
    }
}

// ---------------------------------------------------------------------------
// Included implementation files
// ---------------------------------------------------------------------------

include!("file_classifier_debug_reporter.rs");
include!("file_classifier_tests.rs");
