#![cfg_attr(coverage_nightly, coverage(off))]
//! Cached, cgroup-aware parallelism helper (`GH #2524`).
//!
//! Centralizes thread-count queries using `std::thread::available_parallelism()`
//! behind a `OnceLock` so container cpuset/cgroup quotas are respected everywhere
//! without repeated OS queries or `num_cpus::get_physical()` mismatches.

use std::sync::OnceLock;

static LOGICAL_PARALLELISM: OnceLock<usize> = OnceLock::new();

/// Return the cached container/affinity-aware logical parallelism (`>= 1`).
#[must_use]
pub fn logical_parallelism() -> usize {
    *LOGICAL_PARALLELISM.get_or_init(|| {
        std::thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(1)
            .max(1)
    })
}

/// Clamp a reported physical core count so `physical <= logical` even inside cgroup containers.
#[must_use]
pub fn clamp_physical_cores(raw_physical: usize, logical: usize) -> usize {
    raw_physical.min(logical.max(1)).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logical_parallelism_is_at_least_one_and_stable() {
        let a = logical_parallelism();
        let b = logical_parallelism();
        assert!(a >= 1);
        assert_eq!(a, b);
    }

    #[test]
    fn clamp_physical_cores_respects_cgroup_quota() {
        // Host has 32 physical cores, container quota allows 4 logical cores -> clamped to 4.
        assert_eq!(clamp_physical_cores(32, 4), 4);
        assert_eq!(clamp_physical_cores(0, 4), 1);
        assert_eq!(clamp_physical_cores(8, 16), 8);
    }
}
