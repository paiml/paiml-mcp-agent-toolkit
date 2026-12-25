## Summary
101 tests asserted `result.is_ok() || result.is_err()`, which is true of every result. They name the result now, with the text of the error. The rest of this kind is in features and tests that no build runs.

`pmat tdg` and `pmat analyze tdg` on a path that does not exist said "Permission denied" and "this file is not a source file". They say "Path not found" now.

`test-discovery create-tickets --create` is tested with a GitHub that refuses, and the JavaScript score has to be lower for nested code than for a simple function.

Closes #2734

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
