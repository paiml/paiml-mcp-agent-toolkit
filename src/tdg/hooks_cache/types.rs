#![cfg_attr(coverage_nightly, coverage(off))]
//! Data types for the O(1) Hooks Cache Manager.
//!
//! Contains all structs and enums used for cache entries, gate definitions,
//! gate results, and cache checking.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Level 0: Repo-wide cache entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TreeHashCache {
    /// Git tree hash of HEAD
    pub tree_hash: String,
    /// Overall result (pass/fail)
    pub result: CacheResult,
    /// Per-gate results
    pub gates: HashMap<String, GateCacheEntry>,
    /// Timestamp of cache creation
    pub timestamp: DateTime<Utc>,
    /// PMAT version that created this cache
    pub pmat_version: String,
    /// Config hash (invalidate on config change)
    pub config_hash: String,
}

/// Level 1: Per-gate cache entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GateCacheEntry {
    /// Hash of files relevant to this gate
    pub files_hash: String,
    /// Gate result
    pub result: CacheResult,
    /// Execution time in milliseconds
    pub duration_ms: u64,
    /// Number of files checked
    pub files_checked: usize,
    /// Warnings (if any)
    pub warnings: Vec<String>,
}

/// Cache result enum
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CacheResult {
    Pass,
    Fail,
    Warn,
}

/// Metrics for cache health monitoring (CB-021)
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HooksCacheMetrics {
    pub total_runs: u64,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub avg_cache_hit_time_ms: f64,
    pub avg_cache_miss_time_ms: f64,
    pub last_full_rebuild: Option<DateTime<Utc>>,
    pub cache_size_bytes: u64,
}

/// Result of cache check
#[derive(Debug)]
pub enum CacheCheckResult {
    /// Cache hit - can skip all gates
    Hit {
        result: CacheResult,
        cached_at: DateTime<Utc>,
    },
    /// Cache miss - need to run gates
    Miss { reason: CacheMissReason },
    /// Partial hit - some gates can be skipped
    Partial {
        cached_gates: Vec<String>,
        uncached_gates: Vec<String>,
    },
}

/// Reason for cache miss
#[derive(Debug, Clone)]
pub enum CacheMissReason {
    /// No cache file exists
    NoCacheFile,
    /// Tree hash changed
    TreeHashChanged { old: String, new: String },
    /// Config hash changed
    ConfigHashChanged,
    /// Cache is stale (too old)
    CacheStale { age_hours: i64 },
    /// PMAT version changed
    VersionChanged { old: String, new: String },
    /// Cache file corrupted
    CacheCorrupted(String),
}

impl std::error::Error for CacheMissReason {}

impl std::fmt::Display for CacheMissReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CacheMissReason::NoCacheFile => write!(f, "No cache file exists"),
            CacheMissReason::TreeHashChanged { old, new } => {
                write!(
                    f,
                    "Tree hash changed: {} → {}",
                    old.get(..8).unwrap_or(old),
                    new.get(..8).unwrap_or(new)
                )
            }
            CacheMissReason::ConfigHashChanged => {
                write!(f, "Settings, baseline, hook or --all-files changed")
            }
            CacheMissReason::CacheStale { age_hours } => {
                write!(
                    f,
                    "Cache stale ({}h old, max {}h)",
                    age_hours,
                    super::MAX_CACHE_AGE_HOURS
                )
            }
            CacheMissReason::VersionChanged { old, new } => {
                write!(f, "PMAT version changed: {} → {}", old, new)
            }
            CacheMissReason::CacheCorrupted(msg) => write!(f, "Cache corrupted: {}", msg),
        }
    }
}

// =========================================================================
// Phase 2 & 3: Gate Definition and Results
// =========================================================================
