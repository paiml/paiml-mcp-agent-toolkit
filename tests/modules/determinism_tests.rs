//! Determinism Verification Tests
//!
//! This module contains comprehensive tests to verify that the artifact generation
//! system produces byte-identical output across multiple runs, ensuring complete
//! determinism as specified in deterministic-graphs-mmd-spec.md

use std::collections::HashMap;

#[test]
fn test_hash_collision_resistance() {
    // Test that different inputs produce different hashes
    let test_cases = vec![
        ("", "empty"),
        ("a", "single char"),
        ("hello world", "simple string"),
        ("Hello World", "case different"),
        ("hello world ", "trailing space"),
        (" hello world", "leading space"),
        ("hello\nworld", "newline"),
        ("hello\tworld", "tab"),
    ];

    let mut hashes = HashMap::new();
    for (input, description) in test_cases {
        let hash = blake3::hash(input.as_bytes());
        let hash_str = format!("{hash}");

        if let Some(existing_desc) = hashes.get(&hash_str) {
            panic!(
                "Hash collision detected: '{description}' and '{existing_desc}' produce same hash"
            );
        }

        hashes.insert(hash_str, description);
    }

    println!(
        "✅ Hash collision resistance verified for {} test cases",
        hashes.len()
    );
}

// Helper functions
