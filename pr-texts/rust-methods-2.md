## Summary
`analyze dag` had no node for a method, so every call in a method was missing: a program that is written with `impl` blocks had an empty call graph. Methods now have a node named `Type::method`, and `self.stop()`, `Self::new()` and `Type::new()` are calls of it.

`Vec::new()` was counted as a call of any function named `new`. It no longer is. `analyze graph-metrics` and `context` build on the same graph.

Refs #2747

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
