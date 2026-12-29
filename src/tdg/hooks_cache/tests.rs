#![cfg_attr(coverage_nightly, coverage(off))]

use super::*;
use tempfile::TempDir;

fn create_test_repo() -> anyhow::Result<TempDir> {
    use crate::services::git_snapshot::git_command;

    let temp = TempDir::new()?;

    // Initialize git repo
    let init_out = git_command(temp.path())
        .args(["init", "-q", "--template="])
        .output()?;
    if !init_out.status.success() {
        anyhow::bail!(
            "git init failed: {}",
            String::from_utf8_lossy(&init_out.stderr)
        );
    }

    // Required for a commit, also when the developer signs commits or has hooks for all of them
    for (name, value) in [
        ("user.email", "test@test.com"),
        ("user.name", "Test User"),
        ("commit.gpgsign", "false"),
        ("core.hooksPath", ".git/hooks"),
    ] {
        let _ = git_command(temp.path())
            .args(["config", name, value])
            .output()?;
    }

    // Create a file and commit
    std::fs::write(temp.path().join("test.rs"), "fn main() {}")?;
    let add_out = git_command(temp.path()).args(["add", "."]).output()?;
    if !add_out.status.success() {
        anyhow::bail!(
            "git add failed: {}",
            String::from_utf8_lossy(&add_out.stderr)
        );
    }

    let commit_out = git_command(temp.path())
        .args(["commit", "-m", "initial"])
        .output()?;
    if !commit_out.status.success() {
        anyhow::bail!(
            "git commit failed: {}",
            String::from_utf8_lossy(&commit_out.stderr)
        );
    }

    Ok(temp)
}

#[test]
fn test_cache_manager_init() {
    let temp = TempDir::new().unwrap();
    let manager = HooksCacheManager::new(temp.path());

    manager.init().unwrap();

    assert!(temp.path().join(".pmat/hooks-cache").exists());
    assert!(temp.path().join(".pmat/hooks-cache/gates").exists());
    assert!(temp.path().join(".pmat/hooks-cache/files").exists());
    assert!(temp.path().join(".pmat/hooks-cache/metrics.json").exists());
}

#[test]
fn test_cache_miss_no_file() {
    let temp = TempDir::new().unwrap();
    let manager = HooksCacheManager::new(temp.path());
    manager.init().unwrap();

    let result = manager.check().unwrap();

    match result {
        CacheCheckResult::Miss {
            reason: CacheMissReason::NoCacheFile,
        } => {}
        _ => panic!("Expected NoCacheFile miss"),
    }
}

#[test]
fn test_cache_hit_after_update() {
    let temp = create_test_repo().unwrap();
    let manager = HooksCacheManager::new(temp.path());
    manager.init().unwrap();

    // Update cache
    let gates = std::collections::HashMap::new();
    manager.update(CacheResult::Pass, gates).unwrap();

    // Check should hit
    let result = manager.check().unwrap();

    match result {
        CacheCheckResult::Hit { result, .. } => {
            assert_eq!(result, CacheResult::Pass);
        }
        _ => panic!("Expected cache hit"),
    }
}

#[test]
fn test_cache_clear() {
    let temp = TempDir::new().unwrap();
    let manager = HooksCacheManager::new(temp.path());
    manager.init().unwrap();

    // Create some cache files
    std::fs::write(temp.path().join(".pmat/hooks-cache/tree-hash.json"), "{}").unwrap();

    manager.clear().unwrap();

    // Cache dir should be recreated empty
    assert!(temp.path().join(".pmat/hooks-cache").exists());
    assert!(!temp
        .path()
        .join(".pmat/hooks-cache/tree-hash.json")
        .exists());
}

#[test]
fn test_metrics_recording() {
    let temp = TempDir::new().unwrap();
    let manager = HooksCacheManager::new(temp.path());
    manager.init().unwrap();

    // Record some runs
    manager.record_run(true, 5).unwrap(); // hit
    manager.record_run(true, 7).unwrap(); // hit
    manager.record_run(false, 1000).unwrap(); // miss

    let metrics = manager.get_metrics().unwrap();

    assert_eq!(metrics.total_runs, 3);
    assert_eq!(metrics.cache_hits, 2);
    assert_eq!(metrics.cache_misses, 1);
}

#[test]
fn test_hit_rate_calculation() {
    let temp = TempDir::new().unwrap();
    let manager = HooksCacheManager::new(temp.path());
    manager.init().unwrap();

    manager.record_run(true, 5).unwrap();
    manager.record_run(true, 5).unwrap();
    manager.record_run(true, 5).unwrap();
    manager.record_run(false, 1000).unwrap();

    let hit_rate = manager.hit_rate().unwrap();

    assert!((hit_rate - 0.75).abs() < 0.01);
}

#[test]
fn test_cache_health_check() {
    let temp = TempDir::new().unwrap();
    let manager = HooksCacheManager::new(temp.path());
    manager.init().unwrap();

    // Not enough data
    assert!(manager.is_healthy().unwrap());

    // Add 10 runs with good hit rate
    for _ in 0..8 {
        manager.record_run(true, 5).unwrap();
    }
    for _ in 0..2 {
        manager.record_run(false, 1000).unwrap();
    }

    // 80% hit rate - healthy
    assert!(manager.is_healthy().unwrap());
}

// =========================================================================
// Phase 2: Per-Gate Caching Tests
// =========================================================================

// =========================================================================
// Phase 3: Parallel Execution Tests
// =========================================================================

// =========================================================================
// Additional Coverage Tests
// =========================================================================

#[test]
fn test_cache_miss_corrupted_json() {
    let temp = TempDir::new().unwrap();
    let manager = HooksCacheManager::new(temp.path());
    manager.init().unwrap();

    // Write corrupted JSON
    let cache_path = temp.path().join(".pmat/hooks-cache/tree-hash.json");
    std::fs::write(&cache_path, "{ invalid json ]]").unwrap();

    let result = manager.check().unwrap();
    match result {
        CacheCheckResult::Miss {
            reason: CacheMissReason::CacheCorrupted(_),
        } => {}
        _ => panic!("Expected CacheCorrupted miss"),
    }
}

#[test]
fn test_cache_miss_tree_hash_changed() {
    let temp = create_test_repo().unwrap();
    let manager = HooksCacheManager::new(temp.path());
    manager.init().unwrap();

    // Update cache
    manager
        .update(CacheResult::Pass, std::collections::HashMap::new())
        .unwrap();

    // Modify file and commit to change tree hash
    std::fs::write(
        temp.path().join("test.rs"),
        "fn main() { println!(\"changed\"); }",
    )
    .unwrap();
    let _ = crate::services::git_snapshot::git_command(temp.path())
        .args(["add", "."])
        .output()
        .unwrap();
    let _ = crate::services::git_snapshot::git_command(temp.path())
        .args(["commit", "-m", "change"])
        .output()
        .unwrap();

    // Check should miss due to tree hash change
    let result = manager.check().unwrap();
    match result {
        CacheCheckResult::Miss {
            reason: CacheMissReason::TreeHashChanged { .. },
        } => {}
        _ => panic!("Expected TreeHashChanged miss, got {:?}", result),
    }
}

#[test]
fn test_cache_miss_stale() {
    let temp = create_test_repo().unwrap();
    let manager = HooksCacheManager::new(temp.path());
    manager.init().unwrap();

    // Create cache with old timestamp
    let cache = TreeHashCache {
        tree_hash: manager.get_tree_hash().unwrap(),
        result: CacheResult::Pass,
        gates: std::collections::HashMap::new(),
        timestamp: jiff::Timestamp::now() - jiff::SignedDuration::from_hours(48), // 48 hours old
        pmat_version: env!("CARGO_PKG_VERSION").to_string(),
        config_hash: manager.get_config_hash().unwrap(),
    };

    let cache_path = temp.path().join(".pmat/hooks-cache/tree-hash.json");
    std::fs::write(&cache_path, serde_json::to_string_pretty(&cache).unwrap()).unwrap();

    // Check should miss due to staleness
    let result = manager.check().unwrap();
    match result {
        CacheCheckResult::Miss {
            reason: CacheMissReason::CacheStale { age_hours },
        } => {
            assert!(age_hours >= 48);
        }
        _ => panic!("Expected CacheStale miss, got {:?}", result),
    }
}

#[test]
fn test_cache_miss_version_changed() {
    let temp = create_test_repo().unwrap();
    let manager = HooksCacheManager::new(temp.path());
    manager.init().unwrap();

    // Create cache with different version
    let cache = TreeHashCache {
        tree_hash: manager.get_tree_hash().unwrap(),
        result: CacheResult::Pass,
        gates: std::collections::HashMap::new(),
        timestamp: jiff::Timestamp::now(),
        pmat_version: "0.0.1-fake".to_string(), // Different version
        config_hash: manager.get_config_hash().unwrap(),
    };

    let cache_path = temp.path().join(".pmat/hooks-cache/tree-hash.json");
    std::fs::write(&cache_path, serde_json::to_string_pretty(&cache).unwrap()).unwrap();

    // Check should miss due to version change
    let result = manager.check().unwrap();
    match result {
        CacheCheckResult::Miss {
            reason: CacheMissReason::VersionChanged { old, new },
        } => {
            assert_eq!(old, "0.0.1-fake");
            assert_eq!(new, env!("CARGO_PKG_VERSION"));
        }
        _ => panic!("Expected VersionChanged miss, got {:?}", result),
    }
}

#[test]
fn test_cache_miss_config_changed() {
    let temp = create_test_repo().unwrap();
    let manager = HooksCacheManager::new(temp.path());
    manager.init().unwrap();

    // Create cache with different config hash
    let cache = TreeHashCache {
        tree_hash: manager.get_tree_hash().unwrap(),
        result: CacheResult::Pass,
        gates: std::collections::HashMap::new(),
        timestamp: jiff::Timestamp::now(),
        pmat_version: env!("CARGO_PKG_VERSION").to_string(),
        config_hash: "different_hash".to_string(), // Different config
    };

    let cache_path = temp.path().join(".pmat/hooks-cache/tree-hash.json");
    std::fs::write(&cache_path, serde_json::to_string_pretty(&cache).unwrap()).unwrap();

    // Check should miss due to config change
    let result = manager.check().unwrap();
    match result {
        CacheCheckResult::Miss {
            reason: CacheMissReason::ConfigHashChanged,
        } => {}
        _ => panic!("Expected ConfigHashChanged miss, got {:?}", result),
    }
}

#[test]
fn test_clear_gate_nonexistent() {
    let temp = TempDir::new().unwrap();
    let manager = HooksCacheManager::new(temp.path());
    manager.init().unwrap();

    // Clear nonexistent gate should succeed
    manager.clear_gate("nonexistent").unwrap();
}

#[test]
fn test_cache_miss_reason_display() {
    // Test Display implementations
    let no_cache = CacheMissReason::NoCacheFile;
    assert_eq!(format!("{}", no_cache), "No cache file exists");

    let tree_changed = CacheMissReason::TreeHashChanged {
        old: "abc12345678".to_string(), // Need 8+ chars for truncation
        new: "def45678901".to_string(),
    };
    let tree_str = format!("{}", tree_changed);
    assert!(tree_str.contains("abc12345")); // First 8 chars
    assert!(tree_str.contains("def45678"));

    let config_changed = CacheMissReason::ConfigHashChanged;
    assert_eq!(
        format!("{}", config_changed),
        "Settings, baseline, hook or --all-files changed"
    );

    let stale = CacheMissReason::CacheStale { age_hours: 48 };
    let stale_str = format!("{}", stale);
    assert!(stale_str.contains("48"));
    assert!(stale_str.contains("stale"));

    let version = CacheMissReason::VersionChanged {
        old: "1.0.0".to_string(),
        new: "2.0.0".to_string(),
    };
    let version_str = format!("{}", version);
    assert!(version_str.contains("1.0.0"));
    assert!(version_str.contains("2.0.0"));

    let corrupted = CacheMissReason::CacheCorrupted("bad json".to_string());
    assert!(format!("{}", corrupted).contains("bad json"));
}

#[test]
fn test_cache_result_warn() {
    let temp = create_test_repo().unwrap();
    let manager = HooksCacheManager::new(temp.path());
    manager.init().unwrap();

    // Update cache with Warn result
    manager
        .update(CacheResult::Warn, std::collections::HashMap::new())
        .unwrap();

    // Check should hit with Warn
    let result = manager.check().unwrap();
    match result {
        CacheCheckResult::Hit { result, .. } => {
            assert_eq!(result, CacheResult::Warn);
        }
        _ => panic!("Expected cache hit"),
    }
}

#[test]
fn test_cache_result_fail() {
    let temp = create_test_repo().unwrap();
    let manager = HooksCacheManager::new(temp.path());
    manager.init().unwrap();

    // Update cache with Fail result
    manager
        .update(CacheResult::Fail, std::collections::HashMap::new())
        .unwrap();

    // Check should hit with Fail
    let result = manager.check().unwrap();
    match result {
        CacheCheckResult::Hit { result, .. } => {
            assert_eq!(result, CacheResult::Fail);
        }
        _ => panic!("Expected cache hit"),
    }
}

#[test]
fn test_low_hit_rate_unhealthy() {
    let temp = TempDir::new().unwrap();
    let manager = HooksCacheManager::new(temp.path());
    manager.init().unwrap();

    // Add 10 runs with low hit rate (20%)
    for _ in 0..2 {
        manager.record_run(true, 5).unwrap();
    }
    for _ in 0..8 {
        manager.record_run(false, 1000).unwrap();
    }

    // 20% hit rate - unhealthy (threshold is 60%)
    assert!(!manager.is_healthy().unwrap());
}
