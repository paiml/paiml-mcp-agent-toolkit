## Summary
- The dependency graph named the classes and functions of a Python file `class_0` and `function_0`, at made-up lines and without any import. It takes them from the analyzer behind `pmat context` now, and a file has an edge to each file of the project that it imports.
- The complexity of Python, TypeScript and JavaScript files was a constant or an empty list for callers of these helpers, among them an MCP tool. It comes from the counter behind `pmat analyze complexity`.
- Python functions with `async` and names with `_` in front are marked as such.
- Three tests that demanded this were switched off. They run again.

Closes #2717

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
