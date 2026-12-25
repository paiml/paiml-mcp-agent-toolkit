## Summary
The tests of #2554, #2587, #2614, #2618, #2621 and #2635 in one change: where a command is cut to 50 bytes, how percentages and times are printed, which characters the hooks escape, which grade a score gets, which characters end a word when pmat looks for duplicates, and the names of the TDG levels.

The escape test no longer demands a backslash before a newline: inside of double quotes the shell drops both.

Refs #1644

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
