## Summary
C and C++ use the parser that `pmat query` uses. Where a macro stops the parser, the block reader finds the functions. Java and C# use the block reader.

Before, a function was missing when its `{` is on the next line, when its signature has two lines and, in C++, when it is outside of a class. `if`, `catch` and `lock` were listed as functions.

Functions found in real files, from 3.75.1 to the state after this series:

| Language | Files | 3.75.1 | Now |
|---|---|---|---|
| C | 88 | 880 | 1,128 |
| C++ | 175 | 869 | 3,980 |
| Headers | 36 | 445 | 753 |
| C# | 43 | 4 | 323 |
| Java | 64 | 685 | 554 |

Every function that is gone was a declaration, a variable, a macro, a whole file or an `if`, `for`, `switch` or `catch`.

Refs #2756

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
