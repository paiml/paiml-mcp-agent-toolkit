## Summary
Go was read by the analyzer for C, line by line. Every method was called `func`. The new reader goes through the code block by block: the text before a `{` says whether it is a function. Text in strings and comments does not count.

In 88 real files, 3.75.1 listed 1,469 functions; now it is 1,165. Every one that is gone was a declaration, a variable or an `if`, `for` or `switch`.

Refs #2756

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
