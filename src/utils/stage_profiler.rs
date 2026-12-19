#![cfg_attr(coverage_nightly, coverage(off))]
//! Zero-overhead-when-off stage timing and RSS profiler (`PMAT_PROFILE_STAGES=1`, GH #2522).
//!
//! Writes NDJSON lines to `stderr` (or a configured file path) — NEVER `stdout`,
//! so MCP stdio and `--format json` outputs are byte-identical when enabled.
//! When disabled, `StageProfiler::is_enabled()` performs a single `Relaxed`
//! atomic load and avoids calling `Instant::now()`.

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

static PROFILING_ENABLED: AtomicBool = AtomicBool::new(false);
static PROFILING_INIT: OnceLock<()> = OnceLock::new();

/// Single stage timing + RSS record emitted as NDJSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageSample {
    pub stage: String,
    pub elapsed_ms: u64,
    pub rss_kb: u64,
    pub items: usize,
}

/// Enable stage profiling explicitly (e.g. from `--profile-stages` or tests).
pub fn set_profiling_enabled(enabled: bool) {
    let _ = PROFILING_INIT.set(());
    PROFILING_ENABLED.store(enabled, Ordering::Relaxed);
}

/// Check if stage profiling is active (single `Relaxed` atomic load on hot path).
#[inline]
#[must_use]
pub fn is_profiling_enabled() -> bool {
    PROFILING_INIT.get_or_init(|| {
        let on = std::env::var("PMAT_PROFILE_STAGES")
            .map(|v| matches!(v.as_str(), "1" | "true" | "TRUE" | "yes"))
            .unwrap_or(false);
        PROFILING_ENABLED.store(on, Ordering::Relaxed);
    });
    PROFILING_ENABLED.load(Ordering::Relaxed)
}

/// Read current resident set size (`VmRSS`) in KiB on Linux; returns 0 on unsupported platforms.
#[must_use]
pub fn current_rss_kb() -> u64 {
    #[cfg(target_os = "linux")]
    {
        let Ok(status) = std::fs::read_to_string("/proc/self/status") else {
            return 0;
        };
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                if let Some(num) = rest.split_whitespace().next() {
                    return num.parse::<u64>().unwrap_or(0);
                }
            }
        }
        0
    }
    #[cfg(not(target_os = "linux"))]
    {
        0
    }
}

/// RAII-style stage profiler that records `(stage, elapsed_ms, rss_kb, items)`.
pub struct StageProfiler {
    samples: Vec<StageSample>,
    active: bool,
}

impl StageProfiler {
    /// Construct a profiler honoring `PMAT_PROFILE_STAGES`.
    #[must_use]
    pub fn from_env() -> Self {
        Self::new(is_profiling_enabled())
    }

    /// Construct a profiler with explicit active state.
    #[must_use]
    pub fn new(active: bool) -> Self {
        Self {
            samples: Vec::new(),
            active,
        }
    }

    /// Measure a synchronous stage; performs zero allocations or `Instant::now()` when inactive.
    pub fn measure<T>(&mut self, stage: &str, items: usize, f: impl FnOnce() -> T) -> T {
        if !self.active {
            return f();
        }
        let start = Instant::now();
        let out = f();
        let elapsed_ms = start.elapsed().as_millis() as u64;
        self.samples.push(StageSample {
            stage: stage.to_string(),
            elapsed_ms,
            rss_kb: current_rss_kb(),
            items,
        });
        out
    }

    /// Access recorded samples.
    #[must_use]
    pub fn samples(&self) -> &[StageSample] {
        &self.samples
    }

    /// Write NDJSON lines to any `Write` sink (typically `std::io::stderr()` or a file).
    pub fn write_ndjson<W: Write>(&self, mut sink: W) -> std::io::Result<()> {
        for sample in &self.samples {
            let line = serde_json::to_string(sample).map_err(std::io::Error::other)?;
            writeln!(sink, "{line}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inactive_profiler_records_nothing_and_writes_zero_bytes() {
        let mut prof = StageProfiler::new(false);
        let val = prof.measure("walk", 42, || 7 + 5);
        assert_eq!(val, 12);
        assert!(prof.samples().is_empty());
        let mut sink = Vec::new();
        prof.write_ndjson(&mut sink).expect("write");
        assert!(sink.is_empty());
    }

    #[test]
    fn active_profiler_emits_valid_ndjson_with_stage_and_items() {
        let mut prof = StageProfiler::new(true);
        let val = prof.measure("fts5_prefilter", 128, || 99);
        assert_eq!(val, 99);
        assert_eq!(prof.samples().len(), 1);
        let mut sink = Vec::new();
        prof.write_ndjson(&mut sink).expect("write");
        let text = String::from_utf8(sink).expect("utf8");
        let parsed: StageSample = serde_json::from_str(text.trim()).expect("ndjson");
        assert_eq!(parsed.stage, "fts5_prefilter");
        assert_eq!(parsed.items, 128);
    }
}
