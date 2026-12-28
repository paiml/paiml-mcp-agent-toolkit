#![cfg_attr(coverage_nightly, coverage(off))]
#![deny(clippy::allow_attributes_without_reason)]
//! Canonical JSON normalization for deterministic differential invariance (`#2571`).
//!
//! Inspired by Rattle's `second-reading` harness: moves volatile runtime metadata
//! (`built_at`, `query_time_ms`, `timestamp`, `duration_ms`, `elapsed_ms`,
//! `generated_at`) out of the primary payload into a top-level `"meta"` object
//! and normalizes all JSON object keys into lexicographical (`BTreeMap`) order.

use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Keys considered volatile across otherwise identical runs.
pub const VOLATILE_META_KEYS: &[&str] = &[
    "built_at",
    "query_time_ms",
    "timestamp",
    "duration_ms",
    "elapsed_ms",
    "generated_at",
];

/// Return `true` when `key` is a volatile timestamp or timing field.
#[must_use]
pub fn is_volatile_meta_key(key: &str) -> bool {
    VOLATILE_META_KEYS.contains(&key)
}

/// Canonicalize a JSON value by:
/// 1. Recursively sorting all object keys lexicographically.
/// 2. Moving any volatile timing/timestamp keys into a top-level `"meta"` object.
#[must_use]
pub fn canonicalize_json(value: Value) -> Value {
    let mut meta: BTreeMap<String, Value> = BTreeMap::new();
    let normalized = extract_and_sort(value, &mut meta);
    attach_meta(normalized, meta)
}

/// Pretty-print a canonicalized JSON value.
pub fn to_canonical_json_pretty(value: Value) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(&canonicalize_json(value))
}

fn extract_and_sort(value: Value, meta: &mut BTreeMap<String, Value>) -> Value {
    match value {
        Value::Object(obj) => extract_object(obj, meta),
        Value::Array(arr) => Value::Array(
            arr.into_iter()
                .map(|item| extract_and_sort(item, meta))
                .collect(),
        ),
        other => other,
    }
}

fn extract_object(obj: Map<String, Value>, meta: &mut BTreeMap<String, Value>) -> Value {
    let mut sorted: BTreeMap<String, Value> = BTreeMap::new();
    for (k, v) in obj {
        if is_volatile_meta_key(&k) {
            meta.entry(k).or_insert(v);
        } else {
            sorted.insert(k, extract_and_sort(v, meta));
        }
    }
    let mut out = Map::with_capacity(sorted.len());
    for (k, v) in sorted {
        out.insert(k, v);
    }
    Value::Object(out)
}

fn attach_meta(mut value: Value, meta: BTreeMap<String, Value>) -> Value {
    if let Value::Object(ref mut obj) = value {
        let mut meta_obj = Map::new();
        meta_obj.insert("canonical".to_string(), Value::Bool(true));
        for (k, v) in meta {
            meta_obj.insert(k, v);
        }
        obj.insert("meta".to_string(), Value::Object(meta_obj));
    }
    value
}

/// Return a canonicalized JSON value with the volatile `"meta"` block removed,
/// suitable for byte-for-byte differential invariance comparisons.
#[must_use]
#[cfg(test)]
pub fn canonical_payload_without_meta(value: Value) -> Value {
    let mut canonical = canonicalize_json(value);
    if let Value::Object(ref mut map) = canonical {
        map.remove("meta");
    }
    canonical
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn moves_volatile_keys_to_meta_and_sorts_keys() {
        let raw = json!({
            "z_field": 1,
            "built_at": "2026-12-19T00:00:00Z",
            "a_field": {
                "query_time_ms": 42,
                "b": 2,
                "a": 1
            }
        });
        let canon = canonicalize_json(raw);
        assert!(canon.get("built_at").is_none());
        assert_eq!(canon["meta"]["canonical"], json!(true));
        assert_eq!(canon["meta"]["built_at"], json!("2026-12-19T00:00:00Z"));
        assert_eq!(canon["meta"]["query_time_ms"], json!(42));
        assert!(canon["a_field"].get("query_time_ms").is_none());

        let payload_a = canonical_payload_without_meta(json!({
            "built_at": "t1",
            "violations": [],
            "passed": true
        }));
        let payload_b = canonical_payload_without_meta(json!({
            "passed": true,
            "violations": [],
            "built_at": "t2"
        }));
        assert_eq!(
            serde_json::to_string(&payload_a).expect("serialize a"),
            serde_json::to_string(&payload_b).expect("serialize b")
        );
    }

    #[test]
    fn negative_control_real_diff_diverges() {
        let clean = canonical_payload_without_meta(json!({
            "passed": true,
            "violations": []
        }));
        let dirty = canonical_payload_without_meta(json!({
            "passed": false,
            "violations": [{"message": "complexity exceeded"}]
        }));
        assert_ne!(clean, dirty);
    }
}
