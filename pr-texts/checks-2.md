## Summary
CB-1209 looked for the names of the 13 kernel traits anywhere in the test file. A comment or an import was enough. It reads the file as Rust now and counts the `impl` blocks. `tests/pv_traits.rs` was accepted as a place and never read.

CB-1210 counted the postconditions of all contracts, and zero was a pass. It warns now with the names of the contracts whose equations promise no result, and of those that are not valid YAML.

Refs #2734

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
