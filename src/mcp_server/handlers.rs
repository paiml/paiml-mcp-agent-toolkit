use crate::mcp_server::state_manager::StateManager;
use crate::models::refactor::RefactorConfig;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;
use tracing::debug;

// Refactor operation handlers: start, next_iteration, get_state, stop
include!("handlers_refactor_ops.rs");

// Parameter parsing and state serialization helpers
include!("handlers_parsing.rs");

#[cfg(test)]
mod handlers_parsing_coverage_tests {
    use super::*;
    use crate::models::refactor::RefactorStateMachine;

    #[test]
    fn test_parse_targets_config_and_serialize_state() {
        // parse_targets: valid, missing, invalid element
        let ok = parse_targets(&json!({"targets": ["/a.rs", "/b.rs"]})).expect("targets");
        assert_eq!(ok, vec![PathBuf::from("/a.rs"), PathBuf::from("/b.rs")]);
        assert!(parse_targets(&json!({})).is_err());
        assert!(parse_targets(&json!({"targets": [123]})).is_err());

        // parse_config: full, empty config object, missing config key
        let full = parse_config(&json!({
            "config": {
                "target_complexity": 12,
                "remove_satd": false,
                "max_function_lines": 40,
                "parallel_workers": 2,
                "memory_limit_mb": 256,
                "batch_size": 4
            }
        }))
        .expect("full config");
        assert_eq!(full.target_complexity, 12);
        assert!(!full.remove_satd);
        assert_eq!(full.max_function_lines, 40);
        assert_eq!(full.parallel_workers, 2);
        assert_eq!(full.memory_limit_mb, 256);
        assert_eq!(full.batch_size, 4);

        let _ = parse_config(&json!({"config": {}})).expect("empty config");
        let _ = parse_config(&json!({})).expect("default config");

        // serialize_state
        let sm = RefactorStateMachine::new(vec![PathBuf::from("/a.rs")], full);
        let v = serialize_state(&sm).expect("serialize");
        assert!(v.is_object());
    }
}
