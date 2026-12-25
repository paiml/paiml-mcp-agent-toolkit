## Summary
On a project without any clippy finding, `pmat analyze lint-hotspot` printed the same text for formats that differ otherwise: `json` was the same bytes as `enforcement-json`, and `summary` the same as `detailed`. `--perf` said nothing.

`output.rs` already had a function that keeps the formats apart, `format_clean_output`, with tests. The command called another function, `format_clean_result`, so the tests were green and the output wrong. Now the command calls the tested function, and the other one is gone.

**What changes for you**
- `--format json` has the keys `hotspot`, `density_basis` and `quality_gate`, as it does with findings. It had five more before.
- `--format detailed` has its two extra sections, and `--perf` prints the time.
- `enforcement-json` and `sarif` stay as they are.

Two tests that asked the removed function ask the other one now. One was a copy of a test that stays, and is gone.

Refs #2794

GATE CHANGE: no

## Test plan
- [x] Seen with the published 3.75.1 on a crate without findings: `json` and `enforcement-json` have the same checksum, `summary` and `detailed` too.
- [x] `a_clean_project_gets_the_format_it_asked_for` asks the command for all five formats and fails when two are the same. It passes, with the other 253 tests of the command.
- [x] Commit hooks: format, SATD and clippy.
- [ ] CI green on this PR.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
