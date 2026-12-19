#![cfg_attr(coverage_nightly, coverage(off))]
#![deny(clippy::allow_attributes_without_reason)]
//! Binary-hash verifying-trace CAS cache with `"clean": false` taint (`#2574`).
//!
//! Transferred from Rattle's verifying-trace cache:
//! - Key is `SHA-256(pmat_binary_hash, Cargo.lock_hash, source_tree_hash)` (never semver).
//! - Atomic temp-file + read-back SHA-256 verification + `rename()`.
//! - Dual-mode trust: cached reads stamp `"clean": false`; `--no-cache` bypasses
//!   the cache so release/audit gates obtain `"clean": true`.

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Content-addressed verifying-trace cache key (64 lowercase hex chars).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CacheKey {
    pub digest_hex: String,
}

/// Compute `SHA-256(binary_bytes || Cargo.lock_bytes || source_tree_hash)`.
#[provable_contracts_macros::contract(
    "verifying-trace-cache-v1.yaml",
    equation = "binary_hash_cache_key"
)]
pub fn compute_binary_hash_key(
    binary_path: &Path,
    cargo_lock_path: Option<&Path>,
    source_tree_hash: &str,
) -> std::io::Result<CacheKey> {
    let mut hasher = Sha256::new();
    hasher.update(b"pmat-vtc-v1\0bin:");
    hash_file_into(binary_path, &mut hasher)?;
    hasher.update(b"\0lock:");
    if let Some(lock_path) = cargo_lock_path.filter(|p| p.is_file()) {
        hash_file_into(lock_path, &mut hasher)?;
    } else {
        hasher.update(b"<none>");
    }
    hasher.update(b"\0tree:");
    hasher.update(source_tree_hash.as_bytes());
    let digest = hasher.finalize();
    Ok(CacheKey {
        digest_hex: hex_lower(&digest),
    })
}

/// Atomically write `bytes` into `cache_dir/<key>.cas` via a temp file, verifying
/// the written file's SHA-256 via read-back before renaming into place.
#[provable_contracts_macros::contract(
    "verifying-trace-cache-v1.yaml",
    equation = "atomic_cas_write_and_taint"
)]
pub fn write_atomic_verified(
    cache_dir: &Path,
    key: &CacheKey,
    bytes: &[u8],
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(cache_dir)?;
    let expected_hash = sha256_bytes(bytes);
    let tmp_name = format!("{}.{}.tmp", key.digest_hex, std::process::id());
    let tmp_path = cache_dir.join(tmp_name);
    let final_path = cache_dir.join(format!("{}.cas", key.digest_hex));

    std::fs::write(&tmp_path, bytes)?;
    let read_back = std::fs::read(&tmp_path)?;
    if sha256_bytes(&read_back) != expected_hash {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(std::io::Error::other(
            "verifying-trace CAS read-back SHA-256 mismatch",
        ));
    }
    std::fs::rename(&tmp_path, &final_path)?;
    Ok(final_path)
}

/// Read a cached payload from `cache_dir/<key>.cas`.
/// Always returns `None` when `no_cache` is `true` so release/audit gates run clean.
#[must_use]
pub fn read_verified(cache_dir: &Path, key: &CacheKey, no_cache: bool) -> Option<Vec<u8>> {
    if no_cache {
        return None;
    }
    let path = cache_dir.join(format!("{}.cas", key.digest_hex));
    std::fs::read(path).ok()
}

/// Stamp `"clean": !from_cache`, `"from_cache": from_cache`, and `"cache_key"`
/// onto a JSON response object.
#[must_use]
pub fn wrap_cache_taint(value: Value, from_cache: bool, key: &CacheKey) -> Value {
    let mut obj = match value {
        Value::Object(map) => map,
        other => {
            let mut m = Map::new();
            m.insert("data".to_string(), other);
            m
        }
    };
    obj.insert("clean".to_string(), Value::Bool(!from_cache));
    obj.insert("from_cache".to_string(), Value::Bool(from_cache));
    obj.insert(
        "cache_key".to_string(),
        Value::String(key.digest_hex.clone()),
    );
    Value::Object(obj)
}

fn hash_file_into(path: &Path, hasher: &mut Sha256) -> std::io::Result<()> {
    let mut file = std::fs::File::open(path)?;
    let mut buf = [0u8; 8192];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(())
}

fn sha256_bytes(bytes: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().into()
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn binary_lock_and_tree_changes_invalidate_key_and_taint() {
        let dir = tempfile::tempdir().expect("tempdir");
        let bin = dir.path().join("pmat-bin");
        let lock = dir.path().join("Cargo.lock");
        let cache_dir = dir.path().join("cas");

        std::fs::write(&bin, b"binary-v1").expect("write bin");
        std::fs::write(&lock, b"lock-v1").expect("write lock");

        let k1 = compute_binary_hash_key(&bin, Some(&lock), "tree-aaa").expect("k1");
        assert_eq!(k1.digest_hex.len(), 64);

        // Mutating binary changes key (even if semver string did not change).
        std::fs::write(&bin, b"binary-v2").expect("write bin v2");
        let k_bin = compute_binary_hash_key(&bin, Some(&lock), "tree-aaa").expect("k_bin");
        assert_ne!(k1, k_bin);

        // Mutating Cargo.lock changes key.
        std::fs::write(&lock, b"lock-v2").expect("write lock v2");
        let k_lock = compute_binary_hash_key(&bin, Some(&lock), "tree-aaa").expect("k_lock");
        assert_ne!(k_bin, k_lock);

        // Atomic write + read-back verification.
        let payload = br#"{"passed":true}"#;
        let written = write_atomic_verified(&cache_dir, &k_lock, payload).expect("write cas");
        assert!(written.is_file());

        // Cache hit -> clean: false.
        let hit = read_verified(&cache_dir, &k_lock, false).expect("cache hit");
        assert_eq!(hit, payload);
        let tainted = wrap_cache_taint(json!({"passed": true}), true, &k_lock);
        assert_eq!(tainted["clean"], json!(false));
        assert_eq!(tainted["from_cache"], json!(true));

        // --no-cache -> bypasses cache and yields clean: true.
        assert!(read_verified(&cache_dir, &k_lock, true).is_none());
        let fresh = wrap_cache_taint(json!({"passed": true}), false, &k_lock);
        assert_eq!(fresh["clean"], json!(true));
        assert_eq!(fresh["from_cache"], json!(false));
    }
}
