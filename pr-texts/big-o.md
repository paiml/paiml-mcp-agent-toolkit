## Summary

### A loop ends where its own block ends (#2761)
`analyze big-o` closed a loop at the first `}`. A nested loop after an `if` was reported as O(n), and in Python loops after each other were reported as O(n²). For pmat itself it now finds 910 functions with O(n²) instead of 557.

In C, C++ and Java the declaration of a function looked like a call of itself, so every function without a loop was left out.

### One rule for include and exclude patterns (#2762)
`--include-pattern '*.py'` and `'src/*.rs'` found nothing, `--format sarif` ignored `--exclude-pattern '**/*.py'`, and the other formats ignored a plain word. Now both options are read like in `.gitignore`, for every format, and a pattern that cannot be read is an error.

Only the path inside of the project counts. Before, a project inside of a folder named `build` or `target` had no source files.

Refs #2761
Refs #2762

## Test plan
- [ ] The tests of this change pass.
- [ ] `pmat verify`: format, clippy and unit tests.
- [ ] CI green on this PR.

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
