//! Consolidated CLI E2E integration test binary (#2523).
//!
//! Combines 6 standalone CLI/falsification test files into one `[[test]]`
//! target so `cargo test` and `cargo clippy --all-targets` save 5 full
//! integration-test binary link steps while running the exact same test set.

#[path = "support/pmat_cmd.rs"]
mod pmat_cmd;

#[path = "falsification_version_identifies_the_binary.rs"]
mod falsification_version_identifies_the_binary;

#[path = "init_workspace_t.rs"]
mod init_workspace_t;

#[path = "query_deadline_falsification.rs"]
mod query_deadline_falsification;

#[path = "query_dropped_file_t.rs"]
mod query_dropped_file_t;

#[path = "query_files_flag.rs"]
mod query_files_flag;

#[path = "release_profile_unwind.rs"]
mod release_profile_unwind;

#[path = "second_reading_invariance.rs"]
mod second_reading_invariance;

#[path = "strict_exits_falsification.rs"]
mod strict_exits_falsification;

#[path = "output_budget_falsification.rs"]
mod output_budget_falsification;

#[path = "textgrid_pilot.rs"]
mod textgrid_pilot;

#[path = "showcase_cli.rs"]
mod showcase_cli;
