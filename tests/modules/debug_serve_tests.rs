// DEBUG-002: DAP Server CLI Handler Tests
// Sprint 74 - RED Phase
//
// Tests for `pmat debug serve` command implementation
// These tests drive the creation of async DAP server infrastructure

// RED Test 1: Handler function exists and reports itself unimplemented
//
// This used to spawn `handle_debug_serve` and comment "Server should be running
// now" — it never was; the handler bailed immediately and the task's Err was
// discarded, so the test passed on a handler that binds no socket at all. The
// handler now exits the process with DEBUG_UNIMPLEMENTED_EXIT_CODE, so awaiting
// it here would take the test binary down. Pin the signature and the honest
// diagnostic instead.
#[test]
fn test_debug_serve_handler_exists() {
    // Building the future type-checks the signature without running it.
    let _future = pmat::cli::handlers::debug_handlers::handle_debug_serve(
        15678,
        "127.0.0.1".to_string(),
        None,
    );

    let mut buf = Vec::new();
    pmat::cli::handlers::debug_handlers::write_debug_unimplemented_message(
        &mut buf,
        "serve",
        "DEBUG-002",
        "host=127.0.0.1 port=15678 record_dir=None",
    )
    .expect("write");
    let s = String::from_utf8(buf).expect("utf8");
    assert!(s.contains("DEBUG-002"), "got: {s}");
    assert!(s.contains("not implemented"), "got: {s}");
    assert_eq!(
        pmat::cli::handlers::debug_handlers::DEBUG_UNIMPLEMENTED_EXIT_CODE,
        2,
        "unimplemented must exit 2 (misuse), not 1"
    );
}
