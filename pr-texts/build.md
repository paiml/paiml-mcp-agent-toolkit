## Summary

### Remove the switches that replaced the MCP tool table (#2744)
Since #2746 every build generates the real table. BuildPlan, CARGO_LLVM_COV and SKIP_MCP_TABLES decided about a copy that no longer exists. Only PMAT_FAST_BUILD is left, and it does what it did.

### Name the commit in --version again, and keep it out of development builds (#2745)
build.rs wrote the commit ID into every build and watched HEAD to keep it right, so each commit made the next development build compile the whole crate again. Measured with clippy on an idle machine: 29 s after an empty commit, 0.6 s when the commit is neither recorded nor watched. Leaving out only the ID did not help.

A development build now says "not recorded (development build)". Release builds and all builds in CI record the commit and the worktree state as before.

`pmat --version` had stopped printing the commit altogether in 3.73.0: a shortcut at startup prints only the number. It prints the whole text again, `-V` stays one line, and CI asks the binary it already built.

Closes #2744
Refs #2745

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
