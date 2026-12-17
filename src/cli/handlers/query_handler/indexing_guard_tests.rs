//! Unit tests for the no-rebuild guard helpers in `indexing.rs`.
//! Inputs are passed in directly: no environment reads, no filesystem access.

use super::*;
use std::path::Path;

#[test]
fn refusal_names_reason_index_path_env_var_and_rebuild_flag() {
    let err = refuse_rebuild_if_disabled(
        true,
        "index missing",
        Path::new("/no/such/.pmat/context.idx"),
    );
    let msg = err
        .expect_err("a disabled rebuild must be refused")
        .to_string();
    assert!(msg.contains("index missing"), "{msg}");
    assert!(msg.contains("context.idx"), "{msg}");
    assert!(msg.contains("PMAT_QUERY_NO_REBUILD"), "{msg}");
    assert!(msg.contains("--rebuild-index"), "{msg}");
}

#[test]
fn disabled_guard_lets_a_rebuild_proceed() {
    let ok = refuse_rebuild_if_disabled(false, "index missing", Path::new("context.idx"));
    assert!(ok.is_ok(), "the guard must not refuse when it is off");
}

#[test]
fn explicit_rebuild_flag_disarms_the_guard() {
    assert!(rebuild_guard_applies(true, false));
    assert!(!rebuild_guard_applies(true, true));
    assert!(!rebuild_guard_applies(false, false));
    assert!(!rebuild_guard_applies(false, true));
}
