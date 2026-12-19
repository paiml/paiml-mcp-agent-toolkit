#![cfg_attr(coverage_nightly, coverage(off))]
#![deny(clippy::allow_attributes_without_reason)]
//! Explicit JSON output-budget wrapper (`#2573`).
//!
//! Adds top-level `"version": 1` and `"cut": true | false` to bounded JSON
//! responses. Default ON at 256 KiB (`MCP_DEFAULT_MAX_OUTPUT_BYTES`) for MCP
//! responses (overridable via `max_output_bytes`), and default OFF for CLI
//! unless `--max-output-bytes N` is explicitly passed.

use serde_json::{Map, Value};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Schema version stamped onto budgeted JSON envelopes.
pub const OUTPUT_ENVELOPE_VERSION: u32 = 1;

/// Default maximum JSON response size for MCP tool calls (256 KiB).
pub const MCP_DEFAULT_MAX_OUTPUT_BYTES: usize = 256 * 1024;

/// 0 means unbounded (CLI default OFF).
static CLI_MAX_OUTPUT_BYTES: AtomicUsize = AtomicUsize::new(0);

/// Configure the global CLI `--max-output-bytes` budget (`None` or `Some(0)` disables).
pub fn set_cli_max_output_bytes(limit: Option<usize>) {
    CLI_MAX_OUTPUT_BYTES.store(limit.unwrap_or(0), Ordering::Relaxed);
}

/// Return the active CLI output byte budget, or `None` when unbounded.
#[must_use]
pub fn cli_max_output_bytes() -> Option<usize> {
    let val = CLI_MAX_OUTPUT_BYTES.load(Ordering::Relaxed);
    if val == 0 {
        None
    } else {
        Some(val)
    }
}

/// Apply an explicit JSON output budget to `value`, stamping `"version": 1`
/// and `"cut": true | false`.
#[provable_contracts_macros::contract("output-budget-v1.yaml", equation = "output_budget_envelope")]
#[must_use]
pub fn apply_output_budget(value: Value, max_bytes: Option<usize>) -> Value {
    let mut root = match value {
        Value::Object(map) => map,
        other => {
            let mut m = Map::new();
            m.insert("data".to_string(), other);
            m
        }
    };
    root.insert("version".to_string(), Value::from(OUTPUT_ENVELOPE_VERSION));
    root.insert("cut".to_string(), Value::Bool(false));

    let Some(limit) = max_bytes.filter(|&n| n > 0) else {
        return Value::Object(root);
    };

    let original_bytes = serialized_len(&Value::Object(root.clone()));
    if original_bytes <= limit {
        return Value::Object(root);
    }

    trim_object_to_budget(&mut root, limit, original_bytes);
    Value::Object(root)
}

/// Apply the MCP output budget: defaults to `MCP_DEFAULT_MAX_OUTPUT_BYTES` (256 KiB),
/// overridable via `override_bytes` (`Some(0)` disables truncation).
#[must_use]
pub fn apply_mcp_output_budget(value: Value, override_bytes: Option<usize>) -> Value {
    let budget = match override_bytes {
        Some(0) => None,
        Some(n) => Some(n),
        None => Some(MCP_DEFAULT_MAX_OUTPUT_BYTES),
    };
    apply_output_budget(value, budget)
}

/// Apply the active CLI `--max-output-bytes` budget to a rendered JSON string.
/// Returns the input unchanged when CLI budgeting is OFF (`None`).
#[must_use]
pub fn apply_cli_budget_to_json_str(json_str: String) -> String {
    let Some(limit) = cli_max_output_bytes() else {
        return json_str;
    };
    let Ok(parsed) = serde_json::from_str::<Value>(&json_str) else {
        return json_str;
    };
    let bounded = apply_output_budget(parsed, Some(limit));
    serde_json::to_string_pretty(&bounded).unwrap_or(json_str)
}

fn serialized_len(val: &Value) -> usize {
    serde_json::to_string(val).map_or(usize::MAX, |s| s.len())
}

fn trim_object_to_budget(root: &mut Map<String, Value>, limit: usize, original_bytes: usize) {
    root.insert("cut".to_string(), Value::Bool(true));
    root.insert("budget_bytes".to_string(), Value::from(limit));
    root.insert("original_bytes".to_string(), Value::from(original_bytes));

    // Step 1: shrink arrays (largest first) while keeping valid JSON structure.
    shrink_arrays(root, limit);
    if serialized_len(&Value::Object(root.clone())) <= limit {
        return;
    }

    // Step 2: truncate large string fields.
    shrink_strings(root, limit);
    if serialized_len(&Value::Object(root.clone())) <= limit {
        return;
    }

    // Step 3: drop non-essential payload keys until only the bounded envelope remains.
    let drop_keys: Vec<String> = root
        .keys()
        .filter(|k| {
            !matches!(
                k.as_str(),
                "version" | "cut" | "budget_bytes" | "original_bytes" | "passed"
            )
        })
        .cloned()
        .collect();
    for key in drop_keys {
        root.remove(&key);
        if serialized_len(&Value::Object(root.clone())) <= limit {
            break;
        }
    }
}

fn shrink_arrays(root: &mut Map<String, Value>, limit: usize) {
    let array_keys: Vec<String> = root
        .iter()
        .filter(|(_, v)| v.is_array())
        .map(|(k, _)| k.clone())
        .collect();
    for key in array_keys {
        while serialized_len(&Value::Object(root.clone())) > limit {
            let Some(Value::Array(arr)) = root.get_mut(&key) else {
                break;
            };
            if arr.is_empty() {
                break;
            }
            let new_len = arr.len() / 2;
            arr.truncate(new_len);
        }
    }
}

fn shrink_strings(root: &mut Map<String, Value>, limit: usize) {
    let string_keys: Vec<String> = root
        .iter()
        .filter(|(_, v)| v.is_string())
        .map(|(k, _)| k.clone())
        .collect();
    for key in string_keys {
        if serialized_len(&Value::Object(root.clone())) <= limit {
            break;
        }
        if let Some(Value::String(s)) = root.get_mut(&key) {
            if s.len() > 64 {
                let mut end = 64;
                while !s.is_char_boundary(end) && end > 0 {
                    end -= 1;
                }
                s.truncate(end);
                s.push('…');
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mcp_default_budget_cuts_oversized_payload() {
        let big_items: Vec<Value> = (0..4000)
            .map(|i| json!({ "id": i, "payload": "x".repeat(80) }))
            .collect();
        let raw = json!({ "results": big_items });
        assert!(serialized_len(&raw) > MCP_DEFAULT_MAX_OUTPUT_BYTES);

        let bounded = apply_mcp_output_budget(raw, None);
        assert_eq!(bounded["version"], json!(OUTPUT_ENVELOPE_VERSION));
        assert_eq!(bounded["cut"], json!(true));
        assert!(serialized_len(&bounded) <= MCP_DEFAULT_MAX_OUTPUT_BYTES);
    }

    #[test]
    fn undersized_payload_sets_cut_false() {
        let small = json!({ "results": [1, 2, 3] });
        let bounded = apply_mcp_output_budget(small, None);
        assert_eq!(bounded["version"], json!(OUTPUT_ENVELOPE_VERSION));
        assert_eq!(bounded["cut"], json!(false));
        assert_eq!(bounded["results"], json!([1, 2, 3]));
    }

    #[test]
    fn cli_budget_off_by_default_and_cuts_when_enabled() {
        set_cli_max_output_bytes(None);
        let raw = r#"{"items":["aaaa","bbbb","cccc"]}"#.to_string();
        assert_eq!(apply_cli_budget_to_json_str(raw.clone()), raw);

        set_cli_max_output_bytes(Some(128));
        let large = serde_json::to_string(&json!({ "text": "a".repeat(1000) })).expect("json");
        let out = apply_cli_budget_to_json_str(large);
        let parsed: Value = serde_json::from_str(&out).expect("valid json");
        assert_eq!(parsed["version"], json!(1));
        assert_eq!(parsed["cut"], json!(true));
        set_cli_max_output_bytes(None);
    }
}
