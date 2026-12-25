## Summary
CB-1203 passes when a function has the attribute `#[contract]`. The attribute checks the result only when the equation has postconditions and the build script passes them on. pmat's own build script passes none, so none of its annotations checks a result.

The message of CB-1203 names both numbers now.

Refs #2734

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
