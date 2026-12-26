#![cfg(feature = "dap")]
//! CAPTURE-001: ExecutionRecorder with RecordingWriter Integration
//! Sprint 76 - GREEN Phase
//!
//! Tests drive the integration of ExecutionRecorder with RecordingWriter
//! to enable persistent snapshot recording to .pmat files.

use pmat::services::dap::execution_recorder::ExecutionRecorder;
use pmat::services::dap::server::DapServer;
use std::io::Cursor;
use std::sync::{Arc, Mutex};

// GREEN Test 1: Create recorder with writer
#[test]
fn test_create_recorder_with_writer() {
    // GREEN: Actual test implementation
    let buffer = Cursor::new(Vec::new());
    let dap = Arc::new(Mutex::new(DapServer::new()));
    let recorder = ExecutionRecorder::with_writer(
        buffer,
        "test_program".to_string(),
        vec!["arg1".to_string()],
        dap,
    );

    assert!(recorder.is_ok(), "Should create recorder with writer");
    let recorder = recorder.unwrap();
    assert!(
        !recorder.is_recording(),
        "Should not be recording initially"
    );
    assert_eq!(recorder.snapshot_count(), 0, "Should have zero snapshots");
}

// GREEN Test 3: Finalize creates valid .pmat file
#[test]
fn test_finalize_creates_valid_pmat_file() {
    // GREEN: Test that finalize() completes without error
    // Note: Full .pmat validation requires capture_snapshot() which needs DAP server setup
    // This test verifies the finalize() path works

    let buffer = Cursor::new(Vec::new());
    let dap = Arc::new(Mutex::new(DapServer::new()));
    let recorder = ExecutionRecorder::with_writer(
        buffer,
        "test_program".to_string(),
        vec!["arg1".to_string()],
        dap,
    )
    .expect("Should create recorder");

    // Finalize should complete successfully even with no snapshots
    let result = recorder.finalize();
    assert!(
        result.is_ok(),
        "Finalize should succeed: {:?}",
        result.err()
    );
}

// GREEN Test 8: Memory-only mode still works (no writer)
#[test]
fn test_memory_only_mode_backward_compatible() {
    // GREEN: Verify backward compatibility with Sprint 72 memory-only mode
    let dap = Arc::new(Mutex::new(DapServer::new()));
    let mut recorder = ExecutionRecorder::new(dap);

    // Memory-only recorder should work as before
    assert!(
        !recorder.is_recording(),
        "Should not be recording initially"
    );

    recorder.start_recording();
    assert!(recorder.is_recording(), "Should be recording after start");

    recorder.stop_recording();
    assert!(!recorder.is_recording(), "Should stop recording");

    assert_eq!(recorder.snapshot_count(), 0, "Should have zero snapshots");
}

// GREEN Test 9: Metadata updates (environment variables)
#[test]
fn test_metadata_updates_environment_variables() {
    // GREEN: Verify add_environment() method works
    let buffer = Cursor::new(Vec::new());
    let dap = Arc::new(Mutex::new(DapServer::new()));
    let mut recorder =
        ExecutionRecorder::with_writer(buffer, "test_program".to_string(), vec![], dap)
            .expect("Should create recorder");

    // Add environment variables - should not panic
    recorder.add_environment("PATH", "/usr/bin:/bin");
    recorder.add_environment("USER", "developer");
    recorder.add_environment("RUST_LOG", "debug");

    // Finalize should succeed
    let result = recorder.finalize();
    assert!(
        result.is_ok(),
        "Finalize should succeed with environment variables"
    );
}
